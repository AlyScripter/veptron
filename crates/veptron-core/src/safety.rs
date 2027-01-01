//! Safety-critical HMI state machine, stale-data watchdog, and navigation lifecycle.

use std::time::{Duration, Instant};

use crate::error::CoreError;
use crate::STALE_TIMEOUT_SECS;

/// Autonomous route navigation lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RouteState {
    #[default]
    NoDestination,
    Preview,
    DestinationSet,
    Navigating,
    Completed,
}

/// Vehicle control mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlMode {
    #[default]
    Manual,
    Autonomous,
}

/// Stream liveness state evaluated by `StaleWatchdog`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamHealth {
    #[default]
    Disconnected,
    Live,
    Paused,
    Stale,
}

/// Deterministic watchdog tracking last update time for a sensor/ROS stream.
#[derive(Debug, Clone)]
pub struct StaleWatchdog {
    timeout: Duration,
    last_seen: Option<Instant>,
    paused: bool,
}

impl Default for StaleWatchdog {
    fn default() -> Self {
        Self::new(Duration::from_secs_f64(STALE_TIMEOUT_SECS))
    }
}

impl StaleWatchdog {
    #[must_use]
    pub const fn new(timeout: Duration) -> Self {
        Self { timeout, last_seen: None, paused: false }
    }

    /// Record a fresh frame arrival at `now`.
    pub fn mark_fresh(&mut self, now: Instant) {
        self.last_seen = Some(now);
    }

    /// Pause stale detection (used when Rosbag playback is explicitly paused by the user).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Reset to disconnected state (e.g., on WebSocket close or Stop).
    pub fn reset(&mut self) {
        self.last_seen = None;
        self.paused = false;
    }

    /// Evaluate current health at `now`.
    #[must_use]
    pub fn health(&self, now: Instant) -> StreamHealth {
        if self.paused {
            return StreamHealth::Paused;
        }
        match self.last_seen {
            None => StreamHealth::Disconnected,
            Some(ts) => {
                if now.saturating_duration_since(ts) > self.timeout {
                    StreamHealth::Stale
                } else {
                    StreamHealth::Live
                }
            }
        }
    }
}

/// Safety-critical state machine governing E-Stop latch, control mode, and route navigation.
#[derive(Debug, Clone, Default)]
pub struct SafetyStateMachine {
    estop_latched: bool,
    control_mode: ControlMode,
    route_state: RouteState,
}

impl SafetyStateMachine {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            estop_latched: false,
            control_mode: ControlMode::Manual,
            route_state: RouteState::NoDestination,
        }
    }

    #[must_use]
    pub const fn is_estop_latched(&self) -> bool {
        self.estop_latched
    }

    #[must_use]
    pub const fn control_mode(&self) -> ControlMode {
        self.control_mode
    }

    #[must_use]
    pub const fn route_state(&self) -> RouteState {
        self.route_state
    }

    /// One-click Emergency Stop: immediately latches E-Stop, forces Manual mode, and stops navigation.
    pub fn trigger_estop(&mut self) {
        self.estop_latched = true;
        self.control_mode = ControlMode::Manual;
        if self.route_state == RouteState::Navigating
            || self.route_state == RouteState::DestinationSet
        {
            self.route_state = RouteState::NoDestination;
        }
    }

    /// Explicitly release E-Stop only when confirmed by operator.
    pub fn release_estop(&mut self, operator_confirmed: bool) -> Result<(), CoreError> {
        if !operator_confirmed {
            return Err(CoreError::SafetyInterlock {
                reason: "explicit operator confirmation required to release E-Stop".to_string(),
            });
        }
        self.estop_latched = false;
        Ok(())
    }

    /// Request a control mode change (blocked while E-Stop is latched).
    pub fn set_control_mode(&mut self, mode: ControlMode) -> Result<(), CoreError> {
        if self.estop_latched && mode == ControlMode::Autonomous {
            return Err(CoreError::SafetyInterlock {
                reason: "cannot engage Autonomous mode while E-Stop is latched".to_string(),
            });
        }
        self.control_mode = mode;
        Ok(())
    }

    /// Transition route to preview state.
    pub fn preview_route(&mut self) {
        self.route_state = RouteState::Preview;
    }

    /// Lock destination and start autonomous navigation (blocked if E-Stop is latched).
    pub fn start_navigation(&mut self) -> Result<(), CoreError> {
        if self.estop_latched {
            return Err(CoreError::SafetyInterlock {
                reason: "cannot start navigation while E-Stop is latched".to_string(),
            });
        }
        if !matches!(self.route_state, RouteState::Preview | RouteState::DestinationSet) {
            return Err(CoreError::SafetyInterlock {
                reason: "no destination route selected".to_string(),
            });
        }
        self.route_state = RouteState::Navigating;
        self.control_mode = ControlMode::Autonomous;
        Ok(())
    }

    /// Mark arrival at destination.
    pub fn complete_navigation(&mut self) {
        if self.route_state == RouteState::Navigating {
            self.route_state = RouteState::Completed;
            self.control_mode = ControlMode::Manual;
        }
    }

    /// Cancel route; requires explicit confirmation if actively navigating.
    pub fn cancel_navigation(&mut self, confirmed: bool) -> Result<(), CoreError> {
        if self.route_state == RouteState::Navigating && !confirmed {
            return Err(CoreError::SafetyInterlock {
                reason: "confirmation required to cancel active navigation".to_string(),
            });
        }
        self.route_state = RouteState::NoDestination;
        self.control_mode = ControlMode::Manual;
        Ok(())
    }
}

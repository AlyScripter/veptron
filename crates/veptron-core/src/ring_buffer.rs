//! Fixed-capacity ring buffer ensuring O(1) memory for telemetry charts and rolling logs.

use std::collections::VecDeque;

/// Bounded FIFO ring buffer that drops the oldest item when full.
#[derive(Debug, Clone)]
pub struct RingBuffer<T> {
    capacity: usize,
    buf: VecDeque<T>,
}

impl<T> RingBuffer<T> {
    /// Create a ring buffer with at least capacity 1.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self { capacity: cap, buf: VecDeque::with_capacity(cap) }
    }

    /// Push a new item, evicting the oldest if at capacity.
    pub fn push(&mut self, item: T) {
        if self.buf.len() >= self.capacity {
            let _ = self.buf.pop_front();
        }
        self.buf.push_back(item);
    }

    /// Current number of elements stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// True if no elements are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Maximum configured capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Clear all stored items while retaining allocated memory.
    pub fn clear(&mut self) {
        self.buf.clear();
    }

    /// Borrow the newest item, if any.
    #[must_use]
    pub fn latest(&self) -> Option<&T> {
        self.buf.back()
    }

    /// Iterate from oldest to newest.
    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, T> {
        self.buf.iter()
    }
}

/// Time-series sample for real-time telemetry charts (`Data` page).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TelemetryPoint {
    pub t_sec: f64,
    pub speed_kmh: f64,
    pub steering_deg: f64,
    pub cte_m: f64,
    pub heading_err_deg: f64,
    pub cbf_barrier: f64,
    pub roll_deg: f64,
    pub pitch_deg: f64,
    pub yaw_deg: f64,
    pub odom_x: f64,
    pub odom_y: f64,
}

/// Bounded telemetry history store (default 600 samples = 60 s at 10 Hz).
#[derive(Debug, Clone)]
pub struct TelemetryHistory {
    pub samples: RingBuffer<TelemetryPoint>,
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self::new(600)
    }
}

impl TelemetryHistory {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self { samples: RingBuffer::with_capacity(capacity) }
    }

    pub fn push(&mut self, pt: TelemetryPoint) {
        if pt.t_sec.is_finite() {
            self.samples.push(pt);
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

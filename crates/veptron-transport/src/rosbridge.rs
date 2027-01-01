//! Async Tokio WebSocket `rosbridge_server` v2 client with bounded frames & auto-reconnect.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use veptron_core::{
    validate_ws_url, GpsCoord, ImuSample, LidarRawPoint, LidarScanRaw, OdomPose, RawSensorPacket,
    MAX_LIDAR_POINTS, MAX_WS_FRAME_BYTES,
};

use crate::error::TransportError;

/// Topics subscribed automatically on rosbridge connect (compatible with legacy VEPTRON ROS).
pub const SUBSCRIBE_TOPICS: &[&str] = &[
    "/velodyne_points",
    "/imu",
    "/sensor/imu",
    "/odom",
    "/zed2i/zed_node/odom",
    "/latitude",
    "/longitude",
    "/velocity",
    "/vehicle/speed",
    "/steering_angle",
    "/cte",
    "/heading_error",
    "/yaw",
    "/yaw_imu",
    "/cbf_value",
    "/cbf_active",
    "/obstacle_distance",
];

/// Outbound vehicle/safety commands published over rosbridge.
#[derive(Debug, Clone)]
pub enum RosPublishCommand {
    EmergencyStop(bool),
    NavigationCommand(String),
    WaypointsArray(Vec<GpsCoord>),
    TripData { name: String, description: String, waypoints: Vec<GpsCoord> },
    DestinationCoordinate(GpsCoord),
    ControlMode(String),
}

/// Live connection state reported to the UI.
#[derive(Debug, Clone, Default)]
pub struct RosConnectionStatus {
    pub connected: bool,
    pub subscribed_topics: usize,
    pub last_error: Option<String>,
}

/// Build JSON subscribe packets for all VEPTRON ROS topics.
#[must_use]
pub fn build_subscribe_messages() -> Vec<String> {
    SUBSCRIBE_TOPICS
        .iter()
        .map(|topic| {
            json!({
                "op": "subscribe",
                "topic": topic,
                "throttle_rate": 0,
                "queue_length": 1,
            })
            .to_string()
        })
        .collect()
}

/// Serialize an outbound command into a rosbridge v2 JSON `publish` frame (Flutter-compatible).
#[must_use]
pub fn build_publish_messages(cmd: &RosPublishCommand) -> Vec<String> {
    match cmd {
        RosPublishCommand::EmergencyStop(latched) => vec![json!({
            "op": "publish",
            "topic": "/cbf/emergency_stop",
            "msg": { "data": latched },
        })
        .to_string()],
        RosPublishCommand::NavigationCommand(text) => vec![json!({
            "op": "publish",
            "topic": "/navigation_command",
            "msg": { "data": text },
        })
        .to_string()],
        RosPublishCommand::WaypointsArray(wps) => {
            let wp_objs: Vec<Value> = wps
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    json!({
                        "name": format!("WP {:02}", i + 1),
                        "latitude": g.lat,
                        "longitude": g.lon,
                        "altitude": 10.0,
                        "heading": 0.0,
                        "type": "waypoint",
                    })
                })
                .collect();
            let inner = json!({
                "waypoints": wp_objs,
                "total_count": wps.len(),
                "timestamp": SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64),
            })
            .to_string();
            vec![json!({
                "op": "publish",
                "topic": "/waypoints_array",
                "msg": { "data": inner },
            })
            .to_string()]
        }
        RosPublishCommand::TripData { name, description, waypoints } => {
            let wp_objs: Vec<Value> = waypoints
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    json!({
                        "name": format!("WP {:02}", i + 1),
                        "latitude": g.lat,
                        "longitude": g.lon,
                        "altitude": 10.0,
                        "heading": 0.0,
                        "type": "path",
                    })
                })
                .collect();
            let inner = json!({
                "mission_name": name,
                "description": description,
                "location": "BRIN, Bandung, Indonesia",
                "coordinate_system": "WGS84",
                "source": "CBF_Enhanced",
                "total_waypoints": waypoints.len(),
                "waypoints": wp_objs,
            })
            .to_string();
            vec![json!({
                "op": "publish",
                "topic": "/trip_data",
                "msg": { "data": inner },
            })
            .to_string()]
        }
        RosPublishCommand::DestinationCoordinate(dest) => {
            let coord_json = json!({ "x": dest.lon, "y": dest.lat, "z": 0.0 }).to_string();
            vec![
                json!({
                    "op": "publish",
                    "topic": "/destination_coordinate",
                    "msg": { "data": coord_json },
                })
                .to_string(),
                json!({
                    "op": "publish",
                    "topic": "/destination_lat",
                    "msg": { "data": dest.lat },
                })
                .to_string(),
                json!({
                    "op": "publish",
                    "topic": "/destination_lon",
                    "msg": { "data": dest.lon },
                })
                .to_string(),
            ]
        }
        RosPublishCommand::ControlMode(mode) => vec![json!({
            "op": "publish",
            "topic": "/vehicle/control_mode",
            "msg": { "data": mode },
        })
        .to_string()],
    }
}

/// Serialize an outbound command into its first rosbridge v2 JSON string (convenience helper).
#[must_use]
pub fn build_publish_message(cmd: &RosPublishCommand) -> String {
    build_publish_messages(cmd).into_iter().next().unwrap_or_default()
}

/// Parse one incoming rosbridge text frame into a unified `RawSensorPacket`.
pub fn parse_rosbridge_message(text: &str) -> Result<Option<RawSensorPacket>, TransportError> {
    if text.len() > MAX_WS_FRAME_BYTES {
        return Err(TransportError::PayloadLimit { actual: text.len(), limit: MAX_WS_FRAME_BYTES });
    }
    let root: Value = serde_json::from_str(text)?;
    if root.get("op").and_then(Value::as_str) != Some("publish") {
        return Ok(None);
    }
    let Some(topic) = root.get("topic").and_then(Value::as_str) else {
        return Ok(None);
    };
    let Some(msg) = root.get("msg") else {
        return Ok(None);
    };
    let ts = extract_header_time(msg).unwrap_or_else(now_unix_s);

    let pkt =
        match topic {
            "/velodyne_points" => {
                parse_pointcloud2(msg, ts)?.map(|s| RawSensorPacket::Lidar(Arc::new(s)))
            }
            "/imu" | "/sensor/imu" => Some(RawSensorPacket::Imu(parse_imu(msg, ts))),
            "/odom" | "/zed2i/zed_node/odom" => Some(RawSensorPacket::Odom(parse_odom(msg, ts))),
            "/latitude" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::Latitude { timestamp_s: ts, value: v }),
            "/longitude" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::Longitude { timestamp_s: ts, value: v }),
            "/velocity" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::VelocityMs { timestamp_s: ts, value: v }),
            "/vehicle/speed" => finite_data_f64(msg)
                .map(|kmh| RawSensorPacket::VelocityMs { timestamp_s: ts, value: kmh / 3.6 }),
            "/steering_angle" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::SteeringAngleDeg { timestamp_s: ts, value: v }),
            "/cte" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::CteMeters { timestamp_s: ts, value: v }),
            "/heading_error" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::HeadingErrorDeg { timestamp_s: ts, value: v }),
            "/yaw" | "/yaw_imu" => finite_data_f64(msg).map(|v| RawSensorPacket::YawRad {
                timestamp_s: ts,
                value: if v.abs() > 6.5 { v.to_radians() } else { v },
            }),
            "/cbf_value" => finite_data_f64(msg)
                .map(|v| RawSensorPacket::CbfBarrier { timestamp_s: ts, value: v }),
            "/cbf_active" => msg
                .get("data")
                .and_then(Value::as_bool)
                .map(|active| RawSensorPacket::CbfActive { timestamp_s: ts, active }),
            "/obstacle_distance" => finite_data_f64(msg)
                .map(|m| RawSensorPacket::ObstacleDistance { timestamp_s: ts, meters: m.max(0.0) }),
            _ => None,
        };

    Ok(pkt)
}

/// Async WebSocket loop with exponential backoff reconnect and bounded frame size.
pub async fn run_rosbridge_client(
    url: String,
    packet_tx: mpsc::Sender<RawSensorPacket>,
    mut publish_rx: mpsc::Receiver<RosPublishCommand>,
    status_tx: watch::Sender<RosConnectionStatus>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    if let Err(err) = validate_ws_url(&url) {
        let _ = status_tx.send(RosConnectionStatus {
            connected: false,
            subscribed_topics: 0,
            last_error: Some(err.to_string()),
        });
        return;
    }

    let mut backoff_s = 1_u64;
    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        let mut ws_cfg = WebSocketConfig::default();
        ws_cfg.max_message_size = Some(MAX_WS_FRAME_BYTES);
        ws_cfg.max_frame_size = Some(MAX_WS_FRAME_BYTES);

        match tokio_tungstenite::connect_async_with_config(&url, Some(ws_cfg), false).await {
            Ok((ws_stream, _)) => {
                backoff_s = 1;
                let (mut sink, mut stream) = ws_stream.split();
                let subs = build_subscribe_messages();
                let mut sub_ok = true;
                for msg in &subs {
                    if sink.send(Message::Text(msg.clone().into())).await.is_err() {
                        sub_ok = false;
                        break;
                    }
                }
                if !sub_ok {
                    continue;
                }
                let _ = status_tx.send(RosConnectionStatus {
                    connected: true,
                    subscribed_topics: subs.len(),
                    last_error: None,
                });

                loop {
                    tokio::select! {
                        changed = shutdown_rx.changed() => {
                            if changed.is_err() || *shutdown_rx.borrow() {
                                let _ = sink.close().await;
                                let _ = status_tx.send(RosConnectionStatus::default());
                                return;
                            }
                        }
                        maybe_cmd = publish_rx.recv() => {
                            if let Some(cmd) = maybe_cmd {
                                for payload in build_publish_messages(&cmd) {
                                    if sink.send(Message::Text(payload.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        maybe_msg = stream.next() => {
                            match maybe_msg {
                                Some(Ok(Message::Text(txt))) => {
                                    if let Ok(Some(pkt)) = parse_rosbridge_message(txt.as_str()) {
                                        let _ = packet_tx.try_send(pkt);
                                    }
                                }
                                Some(Ok(Message::Ping(p))) => {
                                    let _ = sink.send(Message::Pong(p)).await;
                                }
                                Some(Ok(Message::Close(_))) | None => break,
                                Some(Err(err)) => {
                                    tracing::warn!(error = %err, "rosbridge receive error");
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                let _ = status_tx.send(RosConnectionStatus {
                    connected: false,
                    subscribed_topics: 0,
                    last_error: Some("connection closed; reconnecting".to_owned()),
                });
            }
            Err(err) => {
                let _ = status_tx.send(RosConnectionStatus {
                    connected: false,
                    subscribed_topics: 0,
                    last_error: Some(err.to_string()),
                });
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff_s)) => {}
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
        backoff_s = (backoff_s * 2).min(8);
    }
}

fn finite_data_f64(msg: &Value) -> Option<f64> {
    msg.get("data").and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn extract_header_time(msg: &Value) -> Option<f64> {
    let stamp = msg.get("header")?.get("stamp")?;
    let secs = stamp.get("secs").or_else(|| stamp.get("sec"))?.as_f64()?;
    let nsecs = stamp.get("nsecs").or_else(|| stamp.get("nanosec"))?.as_f64()?;
    let t = secs + nsecs * 1e-9;
    (t.is_finite() && t > 0.0).then_some(t)
}

fn now_unix_s() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn parse_imu(msg: &Value, ts: f64) -> ImuSample {
    let q = msg.get("orientation");
    let qx = q.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0);
    let qy = q.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0);
    let qz = q.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0);
    let qw = q.and_then(|v| v.get("w")).and_then(Value::as_f64).unwrap_or(1.0);
    let (roll, pitch, yaw) = quat_to_rpy_deg(qx, qy, qz, qw);

    let av = msg.get("angular_velocity");
    let la = msg.get("linear_acceleration");
    ImuSample {
        timestamp_s: ts,
        roll_deg: roll,
        pitch_deg: pitch,
        yaw_deg: yaw,
        angular_vel: [
            av.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0),
            av.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0),
            av.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0),
        ],
        linear_accel: [
            la.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0),
            la.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0),
            la.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0),
        ],
    }
}

fn parse_odom(msg: &Value, ts: f64) -> OdomPose {
    let pos = msg.get("pose").and_then(|p| p.get("pose")).and_then(|p| p.get("position"));
    let ori = msg.get("pose").and_then(|p| p.get("pose")).and_then(|p| p.get("orientation"));
    let lin = msg.get("twist").and_then(|t| t.get("twist")).and_then(|t| t.get("linear"));
    let ang = msg.get("twist").and_then(|t| t.get("twist")).and_then(|t| t.get("angular"));

    let qx = ori.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0);
    let qy = ori.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0);
    let qz = ori.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0);
    let qw = ori.and_then(|v| v.get("w")).and_then(Value::as_f64).unwrap_or(1.0);
    let yaw_rad = (2.0 * (qw * qz + qx * qy)).atan2(1.0 - 2.0 * (qy * qy + qz * qz));

    OdomPose {
        timestamp_s: ts,
        x: pos.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0),
        y: pos.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0),
        z: pos.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0),
        yaw_rad,
        vx: lin.and_then(|v| v.get("x")).and_then(Value::as_f64).unwrap_or(0.0),
        vy: lin.and_then(|v| v.get("y")).and_then(Value::as_f64).unwrap_or(0.0),
        wz: ang.and_then(|v| v.get("z")).and_then(Value::as_f64).unwrap_or(0.0),
    }
}

fn parse_pointcloud2(msg: &Value, ts: f64) -> Result<Option<LidarScanRaw>, TransportError> {
    let point_step = msg.get("point_step").and_then(Value::as_u64).unwrap_or(0) as usize;
    if point_step < 12 {
        return Ok(None);
    }
    let Some(data_b64) = msg.get("data").and_then(Value::as_str) else {
        return Ok(None);
    };
    let raw = base64::engine::general_purpose::STANDARD
        .decode(data_b64)
        .map_err(|e| TransportError::WebSocket(format!("invalid PointCloud2 base64: {e}")))?;

    let mut off_x = 0usize;
    let mut off_y = 4usize;
    let mut off_z = 8usize;
    let mut off_i = None;
    let mut off_ring = None;

    if let Some(fields) = msg.get("fields").and_then(Value::as_array) {
        for f in fields {
            let name = f.get("name").and_then(Value::as_str).unwrap_or("");
            let off = f.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            match name {
                "x" => off_x = off,
                "y" => off_y = off,
                "z" => off_z = off,
                "intensity" => off_i = Some(off),
                "ring" => off_ring = Some(off),
                _ => {}
            }
        }
    }

    let n_raw = (raw.len() / point_step).min(MAX_LIDAR_POINTS);
    let mut points = Vec::with_capacity(n_raw);
    for idx in 0..n_raw {
        let base = idx * point_step;
        let Some(x) = read_f32_le(&raw, base + off_x) else { continue };
        let Some(y) = read_f32_le(&raw, base + off_y) else { continue };
        let Some(z) = read_f32_le(&raw, base + off_z) else { continue };
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            continue;
        }
        let intensity = off_i
            .and_then(|o| read_f32_le(&raw, base + o))
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);
        let ring = off_ring.and_then(|o| read_u16_le(&raw, base + o)).unwrap_or(0);
        points.push(LidarRawPoint { x, y, z, intensity, ring, time: 0.0 });
    }

    let scan = LidarScanRaw { timestamp_s: ts, points };
    scan.validate()?;
    Ok(Some(scan))
}

fn read_f32_le(buf: &[u8], off: usize) -> Option<f32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(f32::from_le_bytes(bytes))
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let bytes: [u8; 2] = buf.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn quat_to_rpy_deg(x: f64, y: f64, z: f64, w: f64) -> (f64, f64, f64) {
    let sinr = 2.0 * (w * x + y * z);
    let cosr = 1.0 - 2.0 * (x * x + y * y);
    let roll = sinr.atan2(cosr).to_degrees();

    let sinp = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0);
    let pitch = sinp.asin().to_degrees();

    let siny = 2.0 * (w * z + x * y);
    let cosy = 1.0 - 2.0 * (y * y + z * z);
    let yaw = siny.atan2(cosy).to_degrees();
    (roll, pitch, yaw)
}

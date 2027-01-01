//! Async Tokio transport clients (`rosbridge` WebSocket, HTTP MJPEG, Linux Native ROS1 gate).

#![forbid(unsafe_code)]

pub mod error;
pub mod map_tiles;
pub mod mjpeg;
pub mod native_ros1;
pub mod rosbridge;
pub mod weather;

pub use error::TransportError;
pub use map_tiles::{fetch_map_tile_blocking, DecodedMapTile, MapTileKey};
pub use mjpeg::{decode_jpeg_to_rgb, extract_next_jpeg, parse_http_endpoint, run_mjpeg_client};
pub use native_ros1::{is_native_ros1_supported, validate_native_ros1, NativeRos1Config};
pub use rosbridge::{
    build_publish_message, build_publish_messages, build_subscribe_messages,
    parse_rosbridge_message, run_rosbridge_client, RosConnectionStatus, RosPublishCommand,
};
pub use weather::{fetch_weather_blocking, parse_weather_json, WeatherIconKind, WeatherSnapshot};

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use serde_json::json;
    use veptron_core::{GpsCoord, RawSensorPacket, MAX_WS_FRAME_BYTES};

    #[test]
    fn test_rosbridge_parse_scalars_imu_odom_and_pointcloud2() -> Result<(), TransportError> {
        let vel_msg = json!({
            "op": "publish",
            "topic": "/velocity",
            "msg": { "data": 4.25 }
        })
        .to_string();
        match parse_rosbridge_message(&vel_msg)? {
            Some(RawSensorPacket::VelocityMs { value, .. }) => assert!((value - 4.25).abs() < 1e-6),
            other => {
                return Err(TransportError::WebSocket(format!("unexpected packet: {other:?}")));
            }
        }

        // Binary PointCloud2 (2 points: one valid, one NaN rejected)
        let mut raw_pc = Vec::new();
        for f in [3.0_f32, -1.0, 0.5] {
            raw_pc.extend_from_slice(&f.to_le_bytes());
        }
        for f in [f32::NAN, 0.0, 0.0] {
            raw_pc.extend_from_slice(&f.to_le_bytes());
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw_pc);
        let pc_msg = json!({
            "op": "publish",
            "topic": "/velodyne_points",
            "msg": {
                "header": { "stamp": { "secs": 100, "nsecs": 500_000_000 } },
                "point_step": 12,
                "fields": [
                    { "name": "x", "offset": 0 },
                    { "name": "y", "offset": 4 },
                    { "name": "z", "offset": 8 }
                ],
                "data": b64
            }
        })
        .to_string();
        match parse_rosbridge_message(&pc_msg)? {
            Some(RawSensorPacket::Lidar(scan)) => {
                assert_eq!(scan.points.len(), 1);
                assert!((scan.points[0].x - 3.0).abs() < 1e-5);
            }
            other => {
                return Err(TransportError::WebSocket(format!("expected Lidar scan: {other:?}")));
            }
        }

        // DoS frame cap > 2 MiB rejected
        let oversized = "a".repeat(MAX_WS_FRAME_BYTES + 1);
        assert!(parse_rosbridge_message(&oversized).is_err());
        Ok(())
    }

    #[test]
    fn test_rosbridge_publish_estop_and_waypoints() {
        let estop = build_publish_message(&RosPublishCommand::EmergencyStop(true));
        assert!(estop.contains("/cbf/emergency_stop"));
        assert!(estop.contains("true"));

        let wps = build_publish_message(&RosPublishCommand::WaypointsArray(vec![GpsCoord {
            lat: -6.882,
            lon: 107.611,
        }]));
        assert!(wps.contains("/waypoints_array"));
        assert!(wps.contains("total_count"));
        assert!(wps.contains("-6.882"));

        let dests = build_publish_messages(&RosPublishCommand::DestinationCoordinate(GpsCoord {
            lat: -6.8824,
            lon: 107.6116,
        }));
        assert_eq!(dests.len(), 3);
        assert!(dests[0].contains("/destination_coordinate"));
        assert!(dests[1].contains("/destination_lat"));
        assert!(dests[2].contains("/destination_lon"));
    }

    #[test]
    fn test_mjpeg_endpoint_and_soi_eoi_extraction() -> Result<(), TransportError> {
        let ep = parse_http_endpoint("http://192.168.1.50:8080/stream?topic=/zed2i")?;
        assert_eq!(ep.host, "192.168.1.50");
        assert_eq!(ep.port, 8080);
        assert_eq!(ep.path_and_query, "/stream?topic=/zed2i");

        let mut buf = vec![0x00, 0x01, 0xFF, 0xD8, 0x11, 0x22, 0xFF, 0xD9, 0xAA];
        let frame = extract_next_jpeg(&mut buf);
        assert_eq!(frame, Some(vec![0xFF, 0xD8, 0x11, 0x22, 0xFF, 0xD9]));
        assert_eq!(buf, vec![0xAA]);
        Ok(())
    }

    #[test]
    fn test_map_tile_urls_and_weather_parse() -> Result<(), TransportError> {
        let light = MapTileKey { z: 18, x: 209_430, y: 136_050, dark: false };
        assert!(light.primary_url().contains("tile.openstreetmap.org/18/209430/136050.png"));
        let dark = MapTileKey { dark: true, ..light };
        assert!(dark.primary_url().contains("tile.openstreetmap.org/18/209430/136050.png"));

        let w = parse_weather_json(
            r#"{"current":{"temp_c":26.4,"condition":{"text":"Partly cloudy"}}}"#,
            "Bandung",
        )?;
        assert!(w.is_live);
        assert_eq!(w.icon_kind, WeatherIconKind::Cloudy);
        assert!((w.temp_c.unwrap_or(0.0) - 26.4).abs() < 1e-4);
        Ok(())
    }
}

//! Configuration persistence (TOML), async 19-column CSV Sensor Recorder, and rolling logs.

#![forbid(unsafe_code)]

pub mod config;
pub mod csv_recorder;
pub mod error;
pub mod logging;

pub use config::{AppConfig, RuntimeEnv};
pub use csv_recorder::{format_utc_iso8601, CsvRecorder};
pub use error::StorageError;
pub use logging::{init_logging, redact_url_secrets};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};
    use veptron_core::{RecordingMode, TelemetrySnapshot, CSV_HEADER_19};

    #[test]
    fn test_app_config_toml_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join("veptron_storage_test_cfg");
        let path = dir.join("config.toml");

        let cfg = AppConfig {
            theme_dark: true,
            bag_speed: 1.5,
            recorder_rate_hz: 20,
            ..AppConfig::default()
        };
        cfg.save(&path)?;

        let loaded = AppConfig::load_or_default(&path);
        assert!(loaded.theme_dark);
        assert!((loaded.bag_speed - 1.5).abs() < 1e-6);
        assert_eq!(loaded.recorder_rate_hz, 20);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn test_utc_iso8601_and_secret_redaction() {
        // 2025-01-01T00:00:00.500Z = 1735689600s + 500ms
        let ts = UNIX_EPOCH + Duration::from_millis(1_735_689_600_500);
        assert_eq!(format_utc_iso8601(ts), "2025-01-01T00:00:00.500Z");

        let raw = "https://maps.example/tile?topic=/cam&api_key=SECRET123&token=XYZ";
        assert_eq!(
            redact_url_secrets(raw),
            "https://maps.example/tile?topic=/cam&api_key=[REDACTED]&token=[REDACTED]"
        );
    }

    #[test]
    fn test_async_csv_recorder_19_columns() -> Result<(), Box<dyn std::error::Error>> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        rt.block_on(async {
            let dir = std::env::temp_dir().join("veptron_storage_test_csv");
            let mut rec = CsvRecorder::start(&dir, RecordingMode::Manual, 20).await?;
            let snap = TelemetrySnapshot {
                timestamp_s: 1.0,
                speed_kmh: 14.2,
                steering_angle_deg: -3.5,
                nearest_obstacle_m: 7.5,
                obstacle_position: "front_left".to_owned(),
                ..TelemetrySnapshot::default()
            };
            let wrote = rec.maybe_record(&snap, &[3.5, 4.2]).await?;
            assert!(wrote);
            let (file_path, rows) = rec.finish().await?;
            assert_eq!(rows, 1);

            let content = std::fs::read_to_string(&file_path)?;
            let lines: Vec<&str> = content.lines().collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0], CSV_HEADER_19);
            assert_eq!(lines[0].split(',').count(), 19);
            assert_eq!(lines[1].split(',').count(), 19);

            let _ = std::fs::remove_dir_all(&dir);
            Ok(())
        })
    }
}

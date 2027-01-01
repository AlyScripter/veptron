//! Async buffered 19-column CSV Sensor Recorder (writes to disk ONLY while recording).

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::fs::{self, File};
use tokio::io::{AsyncWriteExt, BufWriter};
use veptron_core::{format_csv_row, RecordingMode, TelemetrySnapshot, CSV_HEADER_19};

use crate::error::StorageError;

/// Async buffered CSV recorder respecting user-selected mode and rate (`2–20 Hz`).
#[derive(Debug)]
pub struct CsvRecorder {
    writer: BufWriter<File>,
    path: PathBuf,
    mode: RecordingMode,
    rate_hz: u32,
    min_interval: Duration,
    started_at: Instant,
    last_write_at: Option<Instant>,
    rows_written: u64,
}

impl CsvRecorder {
    /// Start a new CSV recording inside `dir` with a safe UTC filename.
    pub async fn start(
        dir: impl AsRef<Path>,
        mode: RecordingMode,
        rate_hz: u32,
    ) -> Result<Self, StorageError> {
        let dir_ref = dir.as_ref();
        validate_safe_dir(dir_ref)?;
        fs::create_dir_all(dir_ref).await?;

        let clamped_hz = rate_hz.clamp(1, 20);
        let stamp = format_utc_filename_stamp(SystemTime::now());
        let file_path = dir_ref.join(format!("veptron_telemetry_{stamp}.csv"));

        let file = File::create(&file_path).await?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        writer.write_all(CSV_HEADER_19.as_bytes()).await?;
        writer.write_all(b"\n").await?;

        Ok(Self {
            writer,
            path: file_path,
            mode,
            rate_hz: clamped_hz,
            min_interval: Duration::from_secs_f64(1.0 / f64::from(clamped_hz)),
            started_at: Instant::now(),
            last_write_at: None,
            rows_written: 0,
        })
    }

    /// Record one telemetry snapshot if the configured sampling interval has elapsed.
    pub async fn maybe_record(
        &mut self,
        snap: &TelemetrySnapshot,
        lidar_ranges_m: &[f32],
    ) -> Result<bool, StorageError> {
        let now = Instant::now();
        if let Some(prev) = self.last_write_at {
            if now.saturating_duration_since(prev) < self.min_interval {
                return Ok(false);
            }
        }
        let iso = format_utc_iso8601(SystemTime::now());
        let line = format_csv_row(&iso, snap, lidar_ranges_m);
        self.writer.write_all(line.as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        self.rows_written += 1;
        self.last_write_at = Some(now);
        if self.rows_written.is_multiple_of(20) {
            self.writer.flush().await?;
        }
        Ok(true)
    }

    /// Flush all buffered rows and close the CSV file cleanly.
    pub async fn finish(mut self) -> Result<(PathBuf, u64), StorageError> {
        self.writer.flush().await?;
        Ok((self.path, self.rows_written))
    }

    #[must_use]
    pub const fn mode(&self) -> RecordingMode {
        self.mode
    }

    #[must_use]
    pub const fn rate_hz(&self) -> u32 {
        self.rate_hz
    }

    #[must_use]
    pub const fn rows_written(&self) -> u64 {
        self.rows_written
    }

    #[must_use]
    pub fn elapsed_s(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64()
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn validate_safe_dir(path: &Path) -> Result<(), StorageError> {
    if path.as_os_str().is_empty() {
        return Err(StorageError::InvalidPath("empty recordings directory".to_owned()));
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(StorageError::InvalidPath(format!(
                "path traversal not allowed: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Convert `SystemTime` to UTC `YYYY-MM-DDTHH:MM:SS.mmmZ` without external date crates.
#[must_use]
pub fn format_utc_iso8601(ts: SystemTime) -> String {
    let (y, m, d, hh, mm, ss, ms) = decompose_utc(ts);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{ms:03}Z")
}

#[must_use]
fn format_utc_filename_stamp(ts: SystemTime) -> String {
    let (y, m, d, hh, mm, ss, ms) = decompose_utc(ts);
    format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}_{ms:03}")
}

/// Howard Hinnant's exact civil-from-days algorithm (UTC).
fn decompose_utc(ts: SystemTime) -> (i64, u32, u32, u32, u32, u32, u32) {
    let dur = ts.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let total_secs = dur.as_secs();
    let ms = dur.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let rem = (total_secs % 86_400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = y + i64::from(m <= 2);
    (year, m, d, hh, mm, ss, ms)
}

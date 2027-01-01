//! Stateful zero-disk streaming ROS1 `.bag` v2.0 player.
//!
//! Keeps only ONE compressed + ONE decompressed chunk in memory at any moment (O(1) RAM)
//! and supports Play/Pause/Loop/Speed (`0.5x–2.0x`) and instant chunk-indexed Seek.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use veptron_core::RawSensorPacket;

use crate::chunk::{decompress_chunk_into, MAX_CHUNK_COMPRESSED_BYTES};
use crate::decode::decode_packet;
use crate::error::BagError;
use crate::index::{
    get_time_s, get_u32, parse_header_fields, read_bag_index, BagIndex, BagMetadata,
};

/// Playback configuration for `BagStreamer`.
#[derive(Debug, Clone, Copy)]
pub struct PlaybackSettings {
    pub speed: f64,
    pub looping: bool,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self { speed: 1.0, looping: true }
    }
}

/// Streaming ROS1 `.bag` v2.0 reader operating 100% in memory (zero disk extraction).
#[derive(Debug)]
pub struct BagStreamer {
    reader: BufReader<File>,
    index: BagIndex,
    chunk_cursor: usize,
    chunk_loaded: bool,
    raw_buf: Vec<u8>,
    dec_buf: Vec<u8>,
    dec_pos: usize,
    current_time_s: f64,
    skip_until_s: Option<f64>,
    pub settings: PlaybackSettings,
}

impl BagStreamer {
    /// Open and index a ROS1 `.bag` v2.0 file without extracting any files to disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, BagError> {
        let file = File::open(path.as_ref())?;
        let file_size = file.metadata()?.len();
        let mut reader = BufReader::with_capacity(2 * 1024 * 1024, file);
        let index = read_bag_index(&mut reader, file_size)?;
        let start_t = index.metadata.start_time_s;

        Ok(Self {
            reader,
            index,
            chunk_cursor: 0,
            chunk_loaded: false,
            raw_buf: Vec::new(),
            dec_buf: Vec::new(),
            dec_pos: 0,
            current_time_s: start_t,
            skip_until_s: None,
            settings: PlaybackSettings::default(),
        })
    }

    /// Inspect bag metadata (duration, topic counts, chunk count, file size).
    #[must_use]
    pub const fn metadata(&self) -> &BagMetadata {
        &self.index.metadata
    }

    /// Current bag playback timestamp in seconds.
    #[must_use]
    pub const fn current_time_s(&self) -> f64 {
        self.current_time_s
    }

    /// Normalized playback progress in `[0.0, 1.0]`.
    #[must_use]
    pub fn progress_fraction(&self) -> f64 {
        let dur = self.index.metadata.duration_s;
        if dur <= 1e-6 {
            return 0.0;
        }
        ((self.current_time_s - self.index.metadata.start_time_s) / dur).clamp(0.0, 1.0)
    }

    /// Set playback speed clamped safely to `[0.25, 4.0]`.
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            self.settings.speed = speed.clamp(0.25, 4.0);
        }
    }

    /// Reset playback back to the first chunk.
    pub fn reset(&mut self) {
        self.chunk_cursor = 0;
        self.chunk_loaded = false;
        self.dec_buf.clear();
        self.dec_pos = 0;
        self.current_time_s = self.index.metadata.start_time_s;
        self.skip_until_s = None;
    }

    /// Seek to a normalized fraction in `[0.0, 1.0]` using the chunk time index.
    pub fn seek_fraction(&mut self, fraction: f64) {
        let frac = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
        let target_s = self.index.metadata.start_time_s + frac * self.index.metadata.duration_s;
        self.seek_to_time(target_s);
    }

    /// Seek directly to `target_s` in O(log N) over indexed chunks.
    pub fn seek_to_time(&mut self, target_s: f64) {
        if self.index.chunks.is_empty() {
            return;
        }
        let clamped =
            target_s.clamp(self.index.metadata.start_time_s, self.index.metadata.end_time_s);
        let idx = self
            .index
            .chunks
            .partition_point(|c| c.end_time_s < clamped)
            .min(self.index.chunks.len().saturating_sub(1));
        self.chunk_cursor = idx;
        self.chunk_loaded = false;
        self.dec_buf.clear();
        self.dec_pos = 0;
        self.current_time_s = clamped;
        self.skip_until_s = Some(clamped);
    }

    fn load_next_chunk(&mut self) -> Result<bool, BagError> {
        if self.chunk_cursor >= self.index.chunks.len() {
            if self.settings.looping && !self.index.chunks.is_empty() {
                self.reset();
            } else {
                return Ok(false);
            }
        }
        let Some(meta) = self.index.chunks.get(self.chunk_cursor).cloned() else {
            return Ok(false);
        };
        if meta.data_len > MAX_CHUNK_COMPRESSED_BYTES {
            return Err(BagError::ChunkTooLarge {
                actual: meta.data_len,
                limit: MAX_CHUNK_COMPRESSED_BYTES,
            });
        }
        self.reader.seek(SeekFrom::Start(meta.data_pos))?;
        self.raw_buf.resize(meta.data_len, 0);
        self.reader.read_exact(&mut self.raw_buf)?;
        decompress_chunk_into(&meta.compression, &self.raw_buf, &mut self.dec_buf)?;
        self.dec_pos = 0;
        self.chunk_loaded = true;
        self.chunk_cursor += 1;
        Ok(true)
    }

    /// Stream and decode the next supported `RawSensorPacket` directly from memory.
    ///
    /// Returns `Ok(None)` only when EOF is reached and `settings.looping == false`.
    pub fn next_packet(&mut self) -> Result<Option<(f64, RawSensorPacket)>, BagError> {
        loop {
            if !self.chunk_loaded || self.dec_pos + 4 > self.dec_buf.len() {
                if !self.load_next_chunk()? {
                    return Ok(None);
                }
                continue;
            }

            let Some(hlen_bytes) = self.dec_buf.get(self.dec_pos..self.dec_pos + 4) else {
                self.chunk_loaded = false;
                continue;
            };
            let Ok(hlen_arr) = hlen_bytes.try_into() else {
                self.chunk_loaded = false;
                continue;
            };
            let hlen = u32::from_le_bytes(hlen_arr) as usize;
            self.dec_pos += 4;

            let Some(hdr_slice) = self.dec_buf.get(self.dec_pos..self.dec_pos + hlen) else {
                self.chunk_loaded = false;
                continue;
            };
            let hdr = parse_header_fields(hdr_slice)?;
            self.dec_pos += hlen;

            let Some(dlen_bytes) = self.dec_buf.get(self.dec_pos..self.dec_pos + 4) else {
                self.chunk_loaded = false;
                continue;
            };
            let Ok(dlen_arr) = dlen_bytes.try_into() else {
                self.chunk_loaded = false;
                continue;
            };
            let dlen = u32::from_le_bytes(dlen_arr) as usize;
            self.dec_pos += 4;

            let Some(payload) = self.dec_buf.get(self.dec_pos..self.dec_pos + dlen) else {
                self.chunk_loaded = false;
                continue;
            };
            self.dec_pos += dlen;

            // Only MESSAGE_DATA records (op = 2)
            let op = hdr.get("op").and_then(|v| v.first().copied()).unwrap_or(0);
            if op != 2 {
                continue;
            }
            let Some(conn_id) = get_u32(&hdr, "conn") else {
                continue;
            };
            let Some(conn) = self.index.connections.get(&conn_id) else {
                continue;
            };
            let Some(kind) = conn.kind else {
                continue;
            };
            let Some(ts) = get_time_s(&hdr, "time") else {
                continue;
            };

            if let Some(skip_t) = self.skip_until_s {
                if ts < skip_t {
                    continue;
                }
                self.skip_until_s = None;
            }

            self.current_time_s = ts;
            match decode_packet(kind, &conn.msg_type, payload, ts) {
                Ok(pkt) => return Ok(Some((ts, pkt))),
                Err(err) => {
                    tracing::warn!(
                        topic = %conn.topic,
                        error = %err,
                        "skipping malformed rosbag message"
                    );
                }
            }
        }
    }
}

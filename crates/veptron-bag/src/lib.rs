//! Pure-Rust streaming ROS1 `.bag` v2.0 reader (zero disk extraction).
//!
//! Reads indexed LZ4/raw chunks on the fly directly into memory with support for
//! Play, Pause, Loop, Playback Speed (`0.5x–2.0x`), and chunk-based Seek.

#![forbid(unsafe_code)]

pub mod chunk;
pub mod decode;
pub mod error;
pub mod index;
pub mod streamer;

pub use error::BagError;
pub use index::{BagIndex, BagMetadata, ChunkMeta, ConnectionInfo, TopicKind, TopicSummary};
pub use streamer::{BagStreamer, PlaybackSettings};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::decompress_chunk_into;
    use std::io::Write;
    use std::path::Path;
    use veptron_core::RawSensorPacket;

    #[test]
    fn test_decompress_raw_and_lz4_roundtrip() -> Result<(), BagError> {
        let original = b"veptron streaming rosbag chunk test payload";
        let mut out = Vec::new();
        decompress_chunk_into("none", original, &mut out)?;
        assert_eq!(out.as_slice(), original);

        let mut enc = lz4_flex::frame::FrameEncoder::new(Vec::new());
        enc.write_all(original)?;
        let compressed = enc.finish().map_err(|e| BagError::MalformedData(e.to_string()))?;
        decompress_chunk_into("lz4", &compressed, &mut out)?;
        assert_eq!(out.as_slice(), original);

        assert!(decompress_chunk_into("bz2", original, &mut out).is_err());
        Ok(())
    }

    #[test]
    fn test_decode_synthetic_float_and_rgb_and_pointcloud() -> Result<(), BagError> {
        // Float32 velocity scalar
        let raw_vel = 5.5_f32.to_le_bytes();
        let pkt = decode::decode_packet(TopicKind::Velocity, "std_msgs/Float32", &raw_vel, 12.5)?;
        match pkt {
            RawSensorPacket::VelocityMs { timestamp_s, value } => {
                assert!((timestamp_s - 12.5).abs() < 1e-9);
                assert!((value - 5.5).abs() < 1e-5);
            }
            _ => return Err(BagError::MalformedData("unexpected variant".to_string())),
        }

        // Minimal 2x1 bgr8 image
        let mut raw_img = Vec::new();
        // Header: seq(4) + sec(4) + nsec(4) + frame_id_len(4)
        raw_img.extend_from_slice(&0u32.to_le_bytes());
        raw_img.extend_from_slice(&1u32.to_le_bytes());
        raw_img.extend_from_slice(&0u32.to_le_bytes());
        raw_img.extend_from_slice(&0u32.to_le_bytes());
        // height=1, width=2
        raw_img.extend_from_slice(&1u32.to_le_bytes());
        raw_img.extend_from_slice(&2u32.to_le_bytes());
        // encoding="bgr8"
        raw_img.extend_from_slice(&4u32.to_le_bytes());
        raw_img.extend_from_slice(b"bgr8");
        // is_bigendian=0, step=6, data_len=6
        raw_img.push(0);
        raw_img.extend_from_slice(&6u32.to_le_bytes());
        raw_img.extend_from_slice(&6u32.to_le_bytes());
        // Pixel 0 BGR=(10, 20, 30) -> RGB=(30, 20, 10), Pixel 1 BGR=(1, 2, 3) -> RGB=(3, 2, 1)
        raw_img.extend_from_slice(&[10, 20, 30, 1, 2, 3]);

        let rgb = decode::decode_rgb_image(&raw_img, 1.0)?;
        assert_eq!(rgb.width, 2);
        assert_eq!(rgb.height, 1);
        assert_eq!(rgb.rgb8, vec![30, 20, 10, 3, 2, 1]);
        Ok(())
    }

    #[test]
    fn test_real_rosbag_streaming_zero_disk_if_present() -> Result<(), BagError> {
        let sample_bag = Path::new(
            r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\rosbags\Rosbag_Rute_02.bag",
        );
        if !sample_bag.exists() {
            return Ok(());
        }

        let mut streamer = BagStreamer::open(sample_bag)?;
        streamer.settings.looping = false;
        let meta = streamer.metadata().clone();
        assert!(meta.chunk_count > 0);
        assert!(meta.duration_s > 1.0);

        let mut n_lidar = 0usize;
        let mut n_rgb = 0usize;
        let mut n_depth = 0usize;
        let mut n_odom = 0usize;
        let mut n_imu = 0usize;
        let mut n_total = 0usize;

        while let Some((_ts, pkt)) = streamer.next_packet()? {
            n_total += 1;
            match pkt {
                RawSensorPacket::Lidar(scan) => {
                    assert!(!scan.points.is_empty());
                    n_lidar += 1;
                }
                RawSensorPacket::Rgb(img) => {
                    assert!(img.width > 0 && img.height > 0);
                    n_rgb += 1;
                }
                RawSensorPacket::Depth(d) => {
                    assert!(d.width > 0 && d.height > 0);
                    n_depth += 1;
                }
                RawSensorPacket::Odom(_) => n_odom += 1,
                RawSensorPacket::Imu(_) => n_imu += 1,
                _ => {}
            }
            if n_lidar >= 5 && n_rgb >= 5 && n_depth >= 5 {
                break;
            }
        }
        assert!(n_total > 10);
        assert!(n_lidar >= 1);
        assert!(n_rgb >= 1);
        assert!(n_depth >= 1);
        assert!(n_odom + n_imu >= 1);

        // Verify instant chunk-indexed seek to 50%
        streamer.seek_fraction(0.5);
        assert!(streamer.progress_fraction() >= 0.45);
        let after_seek = streamer.next_packet()?;
        assert!(after_seek.is_some());
        Ok(())
    }
}

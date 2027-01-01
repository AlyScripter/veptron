//! Bounded in-memory chunk decompression (raw & LZ4) with decompression-bomb protection.

use std::io::Read;

use crate::error::BagError;

/// Hard cap on any single decompressed chunk (64 MiB) to prevent OOM on corrupted bags.
pub const MAX_CHUNK_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
/// Hard cap on compressed chunk size read from disk (64 MiB).
pub const MAX_CHUNK_COMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Decompress a ROS1 chunk payload into the reusable `out` buffer.
pub fn decompress_chunk_into(
    compression: &str,
    raw: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), BagError> {
    out.clear();
    match compression {
        "" | "none" => {
            if raw.len() > MAX_CHUNK_UNCOMPRESSED_BYTES {
                return Err(BagError::ChunkTooLarge {
                    actual: raw.len(),
                    limit: MAX_CHUNK_UNCOMPRESSED_BYTES,
                });
            }
            out.extend_from_slice(raw);
            Ok(())
        }
        "lz4" => {
            let dec = lz4_flex::frame::FrameDecoder::new(raw);
            let limit = (MAX_CHUNK_UNCOMPRESSED_BYTES + 1) as u64;
            let mut limited = dec.take(limit);
            limited.read_to_end(out)?;
            if out.len() > MAX_CHUNK_UNCOMPRESSED_BYTES {
                out.clear();
                return Err(BagError::ChunkTooLarge {
                    actual: MAX_CHUNK_UNCOMPRESSED_BYTES + 1,
                    limit: MAX_CHUNK_UNCOMPRESSED_BYTES,
                });
            }
            Ok(())
        }
        other => Err(BagError::UnsupportedCompression(other.to_string())),
    }
}

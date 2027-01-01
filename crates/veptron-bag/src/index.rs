//! ROS1 `.bag` v2.0 header, connection table, and chunk index parser.
//!
//! Reads ONLY the index section at the end of the `.bag` file + chunk headers
//! so metadata inspection and timeline seeking run in milliseconds with zero disk extraction.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

use byteorder::{LittleEndian, ReadBytesExt};

use crate::error::BagError;

const BAG_MAGIC: &[u8; 13] = b"#ROSBAG V2.0\n";
const MAX_HEADER_BYTES: usize = 1024 * 1024; // 1 MiB safety cap for any single record header

/// Normalized VEPTRON topic role inside a ROS1 `.bag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TopicKind {
    Lidar,
    Rgb,
    Depth,
    CameraInfo,
    Imu,
    Odom,
    Latitude,
    Longitude,
    Velocity,
    SteeringAngle,
    Cte,
    HeadingError,
    Yaw,
    Battery,
    CbfBarrier,
    CbfActive,
    ObstacleDistance,
}

impl TopicKind {
    /// Map a normalized ROS topic name (no trailing slash) to a VEPTRON `TopicKind`.
    #[must_use]
    pub fn from_topic(topic: &str) -> Option<Self> {
        match topic {
            "/velodyne_points" => Some(Self::Lidar),
            "/zed2i/zed_node/left/image_rect_color" | "/camera/image_raw" => Some(Self::Rgb),
            "/zed2i/zed_node/depth/depth_registered" => Some(Self::Depth),
            "/zed2i/zed_node/left/camera_info" => Some(Self::CameraInfo),
            "/imu" | "/sensor/imu" | "/imu/data" | "/imu/data_raw" => Some(Self::Imu),
            "/zed2i/zed_node/odom" | "/odom" => Some(Self::Odom),
            "/latitude" => Some(Self::Latitude),
            "/longitude" => Some(Self::Longitude),
            "/velocity" => Some(Self::Velocity),
            "/steering_angle" => Some(Self::SteeringAngle),
            "/cte" => Some(Self::Cte),
            "/heading_error" => Some(Self::HeadingError),
            "/yaw" | "/yaw_imu" => Some(Self::Yaw),
            "/battery_percentage" => Some(Self::Battery),
            "/cbf_value" | "/cbf/barrier_value" => Some(Self::CbfBarrier),
            "/cbf_active" => Some(Self::CbfActive),
            "/obstacle_distance" | "/vehicle/nearest" => Some(Self::ObstacleDistance),
            _ => None,
        }
    }
}

/// ROS1 connection descriptor (op = 7).
#[derive(Debug, Clone)]
pub struct ConnectionInfo {
    pub id: u32,
    pub topic: String,
    pub msg_type: String,
    pub kind: Option<TopicKind>,
}

/// Indexed chunk location and time span (for O(log N) seeking).
#[derive(Debug, Clone)]
pub struct ChunkMeta {
    pub data_pos: u64,
    pub data_len: usize,
    pub compression: String,
    pub start_time_s: f64,
    pub end_time_s: f64,
}

/// Summary of one topic present in the `.bag`.
#[derive(Debug, Clone)]
pub struct TopicSummary {
    pub topic: String,
    pub msg_type: String,
    pub message_count: u64,
    pub supported: bool,
}

/// High-level metadata extracted instantaneously from the `.bag` index.
#[derive(Debug, Clone)]
pub struct BagMetadata {
    pub file_size_bytes: u64,
    pub start_time_s: f64,
    pub end_time_s: f64,
    pub duration_s: f64,
    pub chunk_count: usize,
    pub topics: Vec<TopicSummary>,
}

/// Parsed index ready for streaming playback.
#[derive(Debug, Clone)]
pub struct BagIndex {
    pub connections: HashMap<u32, ConnectionInfo>,
    pub chunks: Vec<ChunkMeta>,
    pub metadata: BagMetadata,
}

pub(crate) fn norm_topic(topic: &str) -> String {
    topic.trim_end_matches('/').to_string()
}

pub(crate) fn parse_header_fields(buf: &[u8]) -> Result<HashMap<String, Vec<u8>>, BagError> {
    let mut map = HashMap::new();
    let mut pos = 0usize;
    while pos + 4 <= buf.len() {
        let len_bytes: [u8; 4] = buf
            .get(pos..pos + 4)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| BagError::MalformedData("truncated header field length".to_string()))?;
        let flen = u32::from_le_bytes(len_bytes) as usize;
        pos += 4;
        let Some(field) = buf.get(pos..pos + flen) else {
            break;
        };
        pos += flen;
        if let Some(eq) = field.iter().position(|&b| b == b'=') {
            if let (Some(k_bytes), Some(v_bytes)) = (field.get(..eq), field.get(eq + 1..)) {
                let k = String::from_utf8_lossy(k_bytes).to_string();
                map.insert(k, v_bytes.to_vec());
            }
        }
    }
    Ok(map)
}

pub(crate) fn get_u32(hdr: &HashMap<String, Vec<u8>>, key: &str) -> Option<u32> {
    let v = hdr.get(key)?;
    let arr: [u8; 4] = v.get(..4)?.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

pub(crate) fn get_u64(hdr: &HashMap<String, Vec<u8>>, key: &str) -> Option<u64> {
    let v = hdr.get(key)?;
    let arr: [u8; 8] = v.get(..8)?.try_into().ok()?;
    Some(u64::from_le_bytes(arr))
}

pub(crate) fn get_time_s(hdr: &HashMap<String, Vec<u8>>, key: &str) -> Option<f64> {
    let v = hdr.get(key)?;
    let sec_arr: [u8; 4] = v.get(0..4)?.try_into().ok()?;
    let nsec_arr: [u8; 4] = v.get(4..8)?.try_into().ok()?;
    let sec = u32::from_le_bytes(sec_arr) as f64;
    let nsec = u32::from_le_bytes(nsec_arr) as f64;
    Some(sec + nsec * 1e-9)
}

pub(crate) fn get_str(hdr: &HashMap<String, Vec<u8>>, key: &str) -> String {
    hdr.get(key).map(|v| String::from_utf8_lossy(v).to_string()).unwrap_or_default()
}

/// Read and validate the ROS1 `.bag` v2.0 index section without decompressing chunks.
pub fn read_bag_index(
    reader: &mut BufReader<File>,
    file_size_bytes: u64,
) -> Result<BagIndex, BagError> {
    reader.seek(SeekFrom::Start(0))?;
    let mut magic = [0u8; 13];
    reader.read_exact(&mut magic)?;
    if &magic != BAG_MAGIC {
        return Err(BagError::InvalidMagic);
    }

    // BAG_HEADER record (op = 3)
    let hdr_len = reader.read_u32::<LittleEndian>()? as usize;
    if hdr_len > MAX_HEADER_BYTES {
        return Err(BagError::ChunkTooLarge { actual: hdr_len, limit: MAX_HEADER_BYTES });
    }
    let mut hdr_buf = vec![0u8; hdr_len];
    reader.read_exact(&mut hdr_buf)?;
    let bag_hdr = parse_header_fields(&hdr_buf)?;
    let index_pos = get_u64(&bag_hdr, "index_pos").ok_or(BagError::UnindexedBag)?;
    if index_pos == 0 {
        return Err(BagError::UnindexedBag);
    }

    // Seek to index section: CONNECTION (op = 7) and CHUNK_INFO (op = 6)
    reader.seek(SeekFrom::Start(index_pos))?;
    let mut connections: HashMap<u32, ConnectionInfo> = HashMap::new();
    let mut msg_counts: HashMap<u32, u64> = HashMap::new();
    let mut raw_chunks: Vec<(u64, f64, f64)> = Vec::new();

    loop {
        let hlen = match reader.read_u32::<LittleEndian>() {
            Ok(v) => v as usize,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(BagError::Io(e)),
        };
        if hlen > MAX_HEADER_BYTES {
            return Err(BagError::ChunkTooLarge { actual: hlen, limit: MAX_HEADER_BYTES });
        }
        let mut hbuf = vec![0u8; hlen];
        reader.read_exact(&mut hbuf)?;
        let hdr = parse_header_fields(&hbuf)?;
        let op = hdr.get("op").and_then(|v| v.first().copied()).unwrap_or(0);
        let dlen = reader.read_u32::<LittleEndian>()? as usize;

        if op == 7 {
            let conn_id = get_u32(&hdr, "conn").unwrap_or(0);
            let topic = norm_topic(&get_str(&hdr, "topic"));
            if dlen > MAX_HEADER_BYTES {
                return Err(BagError::ChunkTooLarge { actual: dlen, limit: MAX_HEADER_BYTES });
            }
            let mut dbuf = vec![0u8; dlen];
            reader.read_exact(&mut dbuf)?;
            let data_hdr = parse_header_fields(&dbuf)?;
            let msg_type = get_str(&data_hdr, "type");
            let kind = TopicKind::from_topic(&topic);
            connections.insert(conn_id, ConnectionInfo { id: conn_id, topic, msg_type, kind });
        } else if op == 6 {
            let cpos = get_u64(&hdr, "chunk_pos");
            let st = get_time_s(&hdr, "start_time").unwrap_or(0.0);
            let et = get_time_s(&hdr, "end_time").unwrap_or(st);
            if let Some(pos) = cpos {
                raw_chunks.push((pos, st, et));
            }
            // Parse (conn_id: u32, count: u32) entries inside CHUNK_INFO data
            let count = get_u32(&hdr, "count").unwrap_or(0) as usize;
            let expected_bytes = count.saturating_mul(8);
            if expected_bytes <= dlen && expected_bytes <= MAX_HEADER_BYTES {
                let mut cbuf = vec![0u8; dlen];
                reader.read_exact(&mut cbuf)?;
                for i in 0..count {
                    let off = i * 8;
                    if let (Some(c_slice), Some(n_slice)) =
                        (cbuf.get(off..off + 4), cbuf.get(off + 4..off + 8))
                    {
                        if let (Ok(ca), Ok(na)) = (c_slice.try_into(), n_slice.try_into()) {
                            let cid = u32::from_le_bytes(ca);
                            let cnt = u32::from_le_bytes(na) as u64;
                            *msg_counts.entry(cid).or_insert(0) += cnt;
                        }
                    }
                }
            } else {
                reader.seek(SeekFrom::Current(i64::try_from(dlen).unwrap_or(0)))?;
            }
        } else {
            reader.seek(SeekFrom::Current(i64::try_from(dlen).unwrap_or(0)))?;
        }
    }

    // Sort chunks chronologically by start_time, breaking ties by chunk_pos
    raw_chunks.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    let mut chunks = Vec::with_capacity(raw_chunks.len());
    for (cpos, st, et) in raw_chunks {
        reader.seek(SeekFrom::Start(cpos))?;
        let hlen = reader.read_u32::<LittleEndian>()? as usize;
        if hlen > MAX_HEADER_BYTES {
            return Err(BagError::ChunkTooLarge { actual: hlen, limit: MAX_HEADER_BYTES });
        }
        let mut hbuf = vec![0u8; hlen];
        reader.read_exact(&mut hbuf)?;
        let hdr = parse_header_fields(&hbuf)?;
        let compression = get_str(&hdr, "compression");
        let data_len = reader.read_u32::<LittleEndian>()? as usize;
        let data_pos = reader.stream_position()?;
        chunks.push(ChunkMeta {
            data_pos,
            data_len,
            compression,
            start_time_s: st,
            end_time_s: et,
        });
    }

    let start_time_s = chunks.first().map_or(0.0, |c| c.start_time_s);
    let end_time_s = chunks.iter().map(|c| c.end_time_s).fold(start_time_s, f64::max);
    let duration_s = (end_time_s - start_time_s).max(0.0);

    // Aggregate topic summaries (multiple connection IDs can share a topic name)
    let mut by_topic: HashMap<String, TopicSummary> = HashMap::new();
    for conn in connections.values() {
        let cnt = msg_counts.get(&conn.id).copied().unwrap_or(0);
        by_topic.entry(conn.topic.clone()).and_modify(|s| s.message_count += cnt).or_insert_with(
            || TopicSummary {
                topic: conn.topic.clone(),
                msg_type: conn.msg_type.clone(),
                message_count: cnt,
                supported: conn.kind.is_some(),
            },
        );
    }
    let mut topics: Vec<TopicSummary> = by_topic.into_values().collect();
    topics.sort_by(|a, b| a.topic.cmp(&b.topic));

    let metadata = BagMetadata {
        file_size_bytes,
        start_time_s,
        end_time_s,
        duration_s,
        chunk_count: chunks.len(),
        topics,
    };

    Ok(BagIndex { connections, chunks, metadata })
}

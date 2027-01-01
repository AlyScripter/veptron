//! Pure-Rust, zero-`unwrap`, bounds-checked ROS1 binary message deserializers.

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;

use byteorder::{LittleEndian, ReadBytesExt};
use veptron_core::{
    quaternion_to_rpy, CameraIntrinsics, DepthFrame, ImuSample, LidarRawPoint, LidarScanRaw,
    OdomPose, RawSensorPacket, RgbFrame, MAX_LIDAR_POINTS,
};

use crate::error::BagError;
use crate::index::TopicKind;

const MAX_STRING_BYTES: usize = 64 * 1024;
const MAX_IMAGE_DIM: u32 = 8192;

fn read_ros_str(cur: &mut Cursor<&[u8]>) -> Result<String, BagError> {
    let len = cur.read_u32::<LittleEndian>()? as usize;
    if len > MAX_STRING_BYTES {
        return Err(BagError::MalformedData(format!("ROS string length {len} exceeds limit")));
    }
    let mut buf = vec![0u8; len];
    cur.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn skip_ros_header(cur: &mut Cursor<&[u8]>) -> Result<(), BagError> {
    let _seq = cur.read_u32::<LittleEndian>()?;
    let _sec = cur.read_u32::<LittleEndian>()?;
    let _nsec = cur.read_u32::<LittleEndian>()?;
    let _frame_id = read_ros_str(cur)?;
    Ok(())
}

#[inline]
fn read_pc2_val(pt: &[u8], off: usize, dtype: u8) -> Option<f32> {
    match dtype {
        1 => pt.get(off).map(|&b| b as i8 as f32),
        2 => pt.get(off).map(|&b| f32::from(b)),
        3 => pt
            .get(off..off + 2)
            .and_then(|s| s.try_into().ok())
            .map(|a| f32::from(i16::from_le_bytes(a))),
        4 => pt
            .get(off..off + 2)
            .and_then(|s| s.try_into().ok())
            .map(|a| f32::from(u16::from_le_bytes(a))),
        5 => pt
            .get(off..off + 4)
            .and_then(|s| s.try_into().ok())
            .map(|a| i32::from_le_bytes(a) as f32),
        6 => pt
            .get(off..off + 4)
            .and_then(|s| s.try_into().ok())
            .map(|a| u32::from_le_bytes(a) as f32),
        7 => pt.get(off..off + 4).and_then(|s| s.try_into().ok()).map(f32::from_le_bytes),
        8 => pt
            .get(off..off + 8)
            .and_then(|s| s.try_into().ok())
            .map(|a| f64::from_le_bytes(a) as f32),
        _ => None,
    }
}

/// Decode `sensor_msgs/PointCloud2` into a validated `LidarScanRaw`.
pub fn decode_pointcloud2(raw: &[u8], timestamp_s: f64) -> Result<LidarScanRaw, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let _height = cur.read_u32::<LittleEndian>()?;
    let _width = cur.read_u32::<LittleEndian>()?;
    let n_fields = cur.read_u32::<LittleEndian>()? as usize;
    if n_fields > 64 {
        return Err(BagError::MalformedData(format!(
            "unexpected PointCloud2 field count: {n_fields}"
        )));
    }

    let mut fields = Vec::with_capacity(n_fields);
    for _ in 0..n_fields {
        let name = read_ros_str(&mut cur)?;
        let offset = cur.read_u32::<LittleEndian>()? as usize;
        let datatype = cur.read_u8()?;
        let _count = cur.read_u32::<LittleEndian>()?;
        fields.push((name, offset, datatype));
    }

    let _is_bigendian = cur.read_u8()?;
    let point_step = cur.read_u32::<LittleEndian>()? as usize;
    let _row_step = cur.read_u32::<LittleEndian>()?;
    let data_len = cur.read_u32::<LittleEndian>()? as usize;
    let start = cur.position() as usize;

    let Some(pdata) = raw.get(start..start.saturating_add(data_len)) else {
        return Err(BagError::MalformedData("PointCloud2 data truncated".to_string()));
    };
    if point_step == 0 {
        return Err(BagError::MalformedData("PointCloud2 point_step == 0".to_string()));
    }

    let find_opt = |target: &str| -> Option<(usize, u8)> {
        fields.iter().find(|(n, _, _)| n == target).map(|(_, off, dt)| (*off, *dt))
    };
    let (ox, dx) = find_opt("x")
        .ok_or_else(|| BagError::MalformedData("PointCloud2 missing `x`".to_string()))?;
    let (oy, dy) = find_opt("y")
        .ok_or_else(|| BagError::MalformedData("PointCloud2 missing `y`".to_string()))?;
    let (oz, dz) = find_opt("z")
        .ok_or_else(|| BagError::MalformedData("PointCloud2 missing `z`".to_string()))?;
    let f_inten = find_opt("intensity");
    let f_ring = find_opt("ring");
    let f_time = find_opt("time");

    let n_pts = (data_len / point_step).min(MAX_LIDAR_POINTS);
    let mut points = Vec::with_capacity(n_pts);

    for i in 0..n_pts {
        let base = i * point_step;
        let Some(pt) = pdata.get(base..base + point_step) else {
            break;
        };
        let (Some(x), Some(y), Some(z)) =
            (read_pc2_val(pt, ox, dx), read_pc2_val(pt, oy, dy), read_pc2_val(pt, oz, dz))
        else {
            continue;
        };
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            continue;
        }
        let intensity = f_inten
            .and_then(|(o, d)| read_pc2_val(pt, o, d))
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);
        let ring = f_ring
            .and_then(|(o, d)| read_pc2_val(pt, o, d))
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map_or(0, |v| v.min(f32::from(u16::MAX)) as u16);
        let time = f_time
            .and_then(|(o, d)| read_pc2_val(pt, o, d))
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);

        points.push(LidarRawPoint { x, y, z, intensity, ring, time });
    }

    let scan = LidarScanRaw { timestamp_s, points };
    scan.validate()?;
    Ok(scan)
}

/// Decode `sensor_msgs/Image` color frame into tightly packed RGB8 in RAM.
pub fn decode_rgb_image(raw: &[u8], timestamp_s: f64) -> Result<RgbFrame, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let height = cur.read_u32::<LittleEndian>()?;
    let width = cur.read_u32::<LittleEndian>()?;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(BagError::MalformedData(format!(
            "invalid RGB image dimensions: {width}x{height}"
        )));
    }
    let enc = read_ros_str(&mut cur)?.to_lowercase();
    let _is_bigendian = cur.read_u8()?;
    let _step = cur.read_u32::<LittleEndian>()?;
    let data_len = cur.read_u32::<LittleEndian>()? as usize;
    let start = cur.position() as usize;

    let Some(img) = raw.get(start..start.saturating_add(data_len)) else {
        return Err(BagError::MalformedData("RGB image payload truncated".to_string()));
    };

    let n_pix = (width as usize).saturating_mul(height as usize);
    let mut rgb8 = vec![0u8; n_pix.saturating_mul(3)];

    match enc.as_str() {
        "rgb8" => {
            let need = n_pix * 3;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("rgb8 slice too short".to_string()));
            };
            rgb8.copy_from_slice(src);
        }
        "bgr8" => {
            let need = n_pix * 3;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("bgr8 slice too short".to_string()));
            };
            let (dst_chunks, _) = rgb8.as_chunks_mut::<3>();
            let (src_chunks, _) = src.as_chunks::<3>();
            for (dst_px, src_px) in dst_chunks.iter_mut().zip(src_chunks) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
            }
        }
        "bgra8" => {
            let need = n_pix * 4;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("bgra8 slice too short".to_string()));
            };
            let (dst_chunks, _) = rgb8.as_chunks_mut::<3>();
            let (src_chunks, _) = src.as_chunks::<4>();
            for (dst_px, src_px) in dst_chunks.iter_mut().zip(src_chunks) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
            }
        }
        "rgba8" => {
            let need = n_pix * 4;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("rgba8 slice too short".to_string()));
            };
            let (dst_chunks, _) = rgb8.as_chunks_mut::<3>();
            let (src_chunks, _) = src.as_chunks::<4>();
            for (dst_px, src_px) in dst_chunks.iter_mut().zip(src_chunks) {
                dst_px[0] = src_px[0];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[2];
            }
        }
        other => return Err(BagError::UnsupportedImageEncoding(other.to_string())),
    }

    let frame = RgbFrame { timestamp_s, width, height, rgb8 };
    frame.validate()?;
    Ok(frame)
}

/// Decode `sensor_msgs/Image` depth (`32FC1` meters or `16UC1` mm) into `DepthFrame` in RAM.
pub fn decode_depth_image(raw: &[u8], timestamp_s: f64) -> Result<DepthFrame, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let height = cur.read_u32::<LittleEndian>()?;
    let width = cur.read_u32::<LittleEndian>()?;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(BagError::MalformedData(format!(
            "invalid depth image dimensions: {width}x{height}"
        )));
    }
    let enc = read_ros_str(&mut cur)?.to_lowercase();
    let _is_bigendian = cur.read_u8()?;
    let _step = cur.read_u32::<LittleEndian>()?;
    let data_len = cur.read_u32::<LittleEndian>()? as usize;
    let start = cur.position() as usize;

    let Some(img) = raw.get(start..start.saturating_add(data_len)) else {
        return Err(BagError::MalformedData("depth image payload truncated".to_string()));
    };

    let n_pix = (width as usize).saturating_mul(height as usize);
    let mut depth_m = Vec::with_capacity(n_pix);

    match enc.as_str() {
        "32fc1" => {
            let need = n_pix * 4;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("32fc1 slice too short".to_string()));
            };
            let (chunks, _) = src.as_chunks::<4>();
            for &arr in chunks {
                depth_m.push(f32::from_le_bytes(arr));
            }
        }
        "16uc1" => {
            let need = n_pix * 2;
            let Some(src) = img.get(..need) else {
                return Err(BagError::MalformedData("16uc1 slice too short".to_string()));
            };
            let (chunks, _) = src.as_chunks::<2>();
            for &arr in chunks {
                depth_m.push(f32::from(u16::from_le_bytes(arr)) * 0.001);
            }
        }
        other => return Err(BagError::UnsupportedImageEncoding(other.to_string())),
    }

    let frame = DepthFrame { timestamp_s, width, height, depth_m };
    frame.validate()?;
    Ok(frame)
}

/// Decode `sensor_msgs/CameraInfo` into `CameraIntrinsics`.
pub fn decode_camera_info(raw: &[u8]) -> Result<CameraIntrinsics, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let height = cur.read_u32::<LittleEndian>()?;
    let width = cur.read_u32::<LittleEndian>()?;
    let _dist_model = read_ros_str(&mut cur)?;
    let d_len = (cur.read_u32::<LittleEndian>()? as usize).min(32);
    let mut d = Vec::with_capacity(d_len);
    for _ in 0..d_len {
        let val = cur.read_f64::<LittleEndian>()?;
        d.push(if val.is_finite() { val } else { 0.0 });
    }
    let mut k = [[0.0f64; 3]; 3];
    for row in &mut k {
        for cell in row {
            let val = cur.read_f64::<LittleEndian>()?;
            *cell = if val.is_finite() { val } else { 0.0 };
        }
    }
    Ok(CameraIntrinsics { width, height, k, d })
}

/// Decode `sensor_msgs/Imu`.
pub fn decode_imu(raw: &[u8], timestamp_s: f64) -> Result<ImuSample, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let qx = cur.read_f64::<LittleEndian>()?;
    let qy = cur.read_f64::<LittleEndian>()?;
    let qz = cur.read_f64::<LittleEndian>()?;
    let qw = cur.read_f64::<LittleEndian>()?;
    cur.seek(SeekFrom::Current(9 * 8))?; // orientation_covariance
    let wx = cur.read_f64::<LittleEndian>()?;
    let wy = cur.read_f64::<LittleEndian>()?;
    let wz = cur.read_f64::<LittleEndian>()?;
    cur.seek(SeekFrom::Current(9 * 8))?; // angular_velocity_covariance
    let ax = cur.read_f64::<LittleEndian>()?;
    let ay = cur.read_f64::<LittleEndian>()?;
    let az = cur.read_f64::<LittleEndian>()?;

    let (r, p, y) = if qx.is_finite() && qy.is_finite() && qz.is_finite() && qw.is_finite() {
        quaternion_to_rpy(qx, qy, qz, qw)
    } else {
        (0.0, 0.0, 0.0)
    };

    Ok(ImuSample {
        timestamp_s,
        roll_deg: r.to_degrees(),
        pitch_deg: p.to_degrees(),
        yaw_deg: y.to_degrees(),
        angular_vel: [
            if wx.is_finite() { wx } else { 0.0 },
            if wy.is_finite() { wy } else { 0.0 },
            if wz.is_finite() { wz } else { 0.0 },
        ],
        linear_accel: [
            if ax.is_finite() { ax } else { 0.0 },
            if ay.is_finite() { ay } else { 0.0 },
            if az.is_finite() { az } else { 0.0 },
        ],
    })
}

/// Decode `nav_msgs/Odometry`.
pub fn decode_odom(raw: &[u8], timestamp_s: f64) -> Result<OdomPose, BagError> {
    let mut cur = Cursor::new(raw);
    skip_ros_header(&mut cur)?;
    let _child_frame = read_ros_str(&mut cur)?;
    let x = cur.read_f64::<LittleEndian>()?;
    let y = cur.read_f64::<LittleEndian>()?;
    let z = cur.read_f64::<LittleEndian>()?;
    let qx = cur.read_f64::<LittleEndian>()?;
    let qy = cur.read_f64::<LittleEndian>()?;
    let qz = cur.read_f64::<LittleEndian>()?;
    let qw = cur.read_f64::<LittleEndian>()?;
    cur.seek(SeekFrom::Current(36 * 8))?; // pose covariance
    let vx = cur.read_f64::<LittleEndian>()?;
    let vy = cur.read_f64::<LittleEndian>()?;
    let _vz = cur.read_f64::<LittleEndian>()?;
    let _wx = cur.read_f64::<LittleEndian>()?;
    let _wy = cur.read_f64::<LittleEndian>()?;
    let wz = cur.read_f64::<LittleEndian>()?;

    let (_, _, yaw_rad) = quaternion_to_rpy(qx, qy, qz, qw);
    Ok(OdomPose {
        timestamp_s,
        x: if x.is_finite() { x } else { 0.0 },
        y: if y.is_finite() { y } else { 0.0 },
        z: if z.is_finite() { z } else { 0.0 },
        yaw_rad: if yaw_rad.is_finite() { yaw_rad } else { 0.0 },
        vx: if vx.is_finite() { vx } else { 0.0 },
        vy: if vy.is_finite() { vy } else { 0.0 },
        wz: if wz.is_finite() { wz } else { 0.0 },
    })
}

fn decode_scalar(raw: &[u8], msg_type: &str) -> Result<f64, BagError> {
    let mut cur = Cursor::new(raw);
    let val = if msg_type.contains("Float64") || raw.len() >= 8 {
        cur.read_f64::<LittleEndian>()?
    } else if msg_type.contains("Bool") && raw.len() == 1 {
        f64::from(cur.read_u8()?)
    } else {
        f64::from(cur.read_f32::<LittleEndian>()?)
    };
    if val.is_finite() {
        Ok(val)
    } else {
        Err(BagError::MalformedData("non-finite scalar float".to_string()))
    }
}

/// Dispatch a ROS1 binary message into a unified `RawSensorPacket`.
pub fn decode_packet(
    kind: TopicKind,
    msg_type: &str,
    raw: &[u8],
    timestamp_s: f64,
) -> Result<RawSensorPacket, BagError> {
    match kind {
        TopicKind::Lidar => {
            Ok(RawSensorPacket::Lidar(Arc::new(decode_pointcloud2(raw, timestamp_s)?)))
        }
        TopicKind::Rgb => Ok(RawSensorPacket::Rgb(Arc::new(decode_rgb_image(raw, timestamp_s)?))),
        TopicKind::Depth => {
            Ok(RawSensorPacket::Depth(Arc::new(decode_depth_image(raw, timestamp_s)?)))
        }
        TopicKind::CameraInfo => Ok(RawSensorPacket::CameraInfo(decode_camera_info(raw)?)),
        TopicKind::Imu => Ok(RawSensorPacket::Imu(decode_imu(raw, timestamp_s)?)),
        TopicKind::Odom => Ok(RawSensorPacket::Odom(decode_odom(raw, timestamp_s)?)),
        TopicKind::Latitude => {
            Ok(RawSensorPacket::Latitude { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::Longitude => {
            Ok(RawSensorPacket::Longitude { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::Velocity => {
            Ok(RawSensorPacket::VelocityMs { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::SteeringAngle => Ok(RawSensorPacket::SteeringAngleDeg {
            timestamp_s,
            value: decode_scalar(raw, msg_type)?,
        }),
        TopicKind::Cte => {
            Ok(RawSensorPacket::CteMeters { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::HeadingError => Ok(RawSensorPacket::HeadingErrorDeg {
            timestamp_s,
            value: decode_scalar(raw, msg_type)?,
        }),
        TopicKind::Yaw => {
            Ok(RawSensorPacket::YawRad { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::Battery => {
            Ok(RawSensorPacket::BatteryPct { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::CbfBarrier => {
            Ok(RawSensorPacket::CbfBarrier { timestamp_s, value: decode_scalar(raw, msg_type)? })
        }
        TopicKind::CbfActive => Ok(RawSensorPacket::CbfActive {
            timestamp_s,
            active: decode_scalar(raw, msg_type)? > 0.5,
        }),
        TopicKind::ObstacleDistance => Ok(RawSensorPacket::ObstacleDistance {
            timestamp_s,
            meters: decode_scalar(raw, msg_type)?,
        }),
    }
}

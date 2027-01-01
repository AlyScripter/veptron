//! Lightweight pure-Tokio HTTP MJPEG video stream decoder (bounded 2 MiB JPEG frames).

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use image::ImageFormat;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use veptron_core::{validate_http_url, RawSensorPacket, RgbFrame, MAX_JPEG_BYTES};

use crate::error::TransportError;

/// Parsed HTTP endpoint for `web_video_server` MJPEG stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpEndpoint {
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
}

/// Parse an `http://host[:port]/path` URL into host, port, and request target.
pub fn parse_http_endpoint(url: &str) -> Result<HttpEndpoint, TransportError> {
    validate_http_url(url)?;
    let trimmed = url.trim();
    let rest = trimmed.strip_prefix("http://").ok_or_else(|| {
        TransportError::Mjpeg("only plain http:// MJPEG stream supported".to_owned())
    })?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let port = p
                .parse::<u16>()
                .map_err(|_| TransportError::Mjpeg(format!("invalid port in URL: {url}")))?;
            (h.to_owned(), port)
        }
        None => (authority.to_owned(), 80),
    };
    if host.is_empty() {
        return Err(TransportError::Mjpeg("empty host in MJPEG URL".to_owned()));
    }
    Ok(HttpEndpoint { host, port, path_and_query })
}

/// Extract the next complete JPEG frame (`0xFF 0xD8` .. `0xFF 0xD9`) from a streaming byte buffer.
pub fn extract_next_jpeg(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    let soi = buf.windows(2).position(|w| w == [0xFF, 0xD8])?;
    if soi > 0 {
        buf.drain(..soi);
    }
    let eoi_rel = buf[2..].windows(2).position(|w| w == [0xFF, 0xD9])?;
    let end = 2 + eoi_rel + 2;
    let frame = buf[..end].to_vec();
    buf.drain(..end);
    Some(frame)
}

/// Decode raw JPEG bytes in memory into an `RgbFrame` (bounded by `MAX_JPEG_BYTES`).
pub fn decode_jpeg_to_rgb(jpeg_bytes: &[u8], timestamp_s: f64) -> Result<RgbFrame, TransportError> {
    if jpeg_bytes.len() > MAX_JPEG_BYTES {
        return Err(TransportError::PayloadLimit {
            actual: jpeg_bytes.len(),
            limit: MAX_JPEG_BYTES,
        });
    }
    let dyn_img = image::load_from_memory_with_format(jpeg_bytes, ImageFormat::Jpeg)
        .map_err(|e| TransportError::Mjpeg(e.to_string()))?;
    let rgb = dyn_img.to_rgb8();
    let frame =
        RgbFrame { timestamp_s, width: rgb.width(), height: rgb.height(), rgb8: rgb.into_raw() };
    frame.validate()?;
    Ok(frame)
}

/// Async MJPEG client streaming decoded `RgbFrame`s into the unified `RawSensorPacket` channel.
pub async fn run_mjpeg_client(
    url: String,
    packet_tx: mpsc::Sender<RawSensorPacket>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Ok(endpoint) = parse_http_endpoint(&url) else {
        tracing::warn!("invalid MJPEG endpoint URL");
        return;
    };

    let mut backoff_s = 1_u64;
    let mut ring = Vec::with_capacity(256 * 1024);
    let mut chunk = vec![0u8; 32 * 1024];

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        let addr = format!("{}:{}", endpoint.host, endpoint.port);
        if let Ok(mut stream) = TcpStream::connect(&addr).await {
            backoff_s = 1;
            let req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: keep-alive\r\n\r\n",
                endpoint.path_and_query, endpoint.host
            );
            if stream.write_all(req.as_bytes()).await.is_ok() {
                ring.clear();
                loop {
                    tokio::select! {
                        _ = shutdown_rx.changed() => {
                            if *shutdown_rx.borrow() {
                                return;
                            }
                        }
                        read_res = stream.read(&mut chunk) => {
                            match read_res {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    ring.extend_from_slice(&chunk[..n]);
                                    if ring.len() > MAX_JPEG_BYTES * 2 {
                                        ring.clear();
                                        continue;
                                    }
                                    while let Some(jpeg) = extract_next_jpeg(&mut ring) {
                                        let ts = SystemTime::now()
                                            .duration_since(UNIX_EPOCH)
                                            .map_or(0.0, |d| d.as_secs_f64());
                                        if let Ok(rgb) = decode_jpeg_to_rgb(&jpeg, ts) {
                                            let _ = packet_tx.try_send(RawSensorPacket::Rgb(Arc::new(rgb)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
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

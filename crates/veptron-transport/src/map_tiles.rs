//! Async-friendly raster map tile fetcher (OSM + local cache + instant Dark Mode filter).
//!
//! Uses `tile.openstreetmap.org` (same primary source as Flutter `FallbackTileLayer`) for both
//! Light and Dark modes, applying an automotive low-glare dark color filter in memory for Dark
//! Mode so tiles are never blocked by third-party dark CDNs and switch themes instantaneously.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::TransportError;

const MAX_TILE_BYTES: usize = 512 * 1024;
const USER_AGENT: &str = "VEPTRON-Dashboard/1.0 (contact@veptron.com)";

/// Unique slippy-map tile coordinate and theme polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapTileKey {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub dark: bool,
}

impl MapTileKey {
    /// Primary tile URL matching Flutter `FallbackTileLayer` (`tile.openstreetmap.org`).
    #[must_use]
    pub fn primary_url(self) -> String {
        format!("https://tile.openstreetmap.org/{}/{}/{}.png", self.z, self.x, self.y)
    }

    /// Fallback tile URL if primary host is unreachable.
    #[must_use]
    pub fn fallback_url(self) -> String {
        let sub = ['a', 'b', 'c', 'd'][((self.x + self.y) % 4) as usize];
        format!(
            "https://{sub}.basemaps.cartocdn.com/light_all/{}/{}/{}.png",
            self.z, self.x, self.y
        )
    }

    /// Shared OSM raw PNG cache path (reused cleanly for both Light and Dark modes).
    fn cache_path(self, cache_root: &Path) -> PathBuf {
        cache_root.join("osm").join(format!("{}_{}_{}.png", self.z, self.x, self.y))
    }
}

/// Decoded RGBA8 raster tile ready for GPU texture upload in `veptron-ui`.
#[derive(Debug, Clone)]
pub struct DecodedMapTile {
    pub key: MapTileKey,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Fetch (or load from shared local OSM cache) and decode one 256×256 raster tile.
pub fn fetch_map_tile_blocking(
    key: MapTileKey,
    cache_root: Option<&Path>,
) -> Result<DecodedMapTile, TransportError> {
    if let Some(root) = cache_root {
        let cp = key.cache_path(root);
        if let Ok(bytes) = fs::read(&cp) {
            if let Ok(tile) = decode_tile_bytes(key, &bytes) {
                return Ok(tile);
            }
        }
    }

    let bytes =
        download_bytes(&key.primary_url()).or_else(|_| download_bytes(&key.fallback_url()))?;

    let decoded = decode_tile_bytes(key, &bytes)?;

    if let Some(root) = cache_root {
        let cp = key.cache_path(root);
        if let Some(parent) = cp.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(cp, &bytes);
    }

    Ok(decoded)
}

fn download_bytes(url: &str) -> Result<Vec<u8>, TransportError> {
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).build();
    let agent: ureq::Agent = config.into();
    let mut resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "image/png,image/jpeg,image/*")
        .call()
        .map_err(|e| TransportError::Mjpeg(format!("tile HTTP error: {e}")))?;

    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_TILE_BYTES as u64)
        .read_to_vec()
        .map_err(|e| TransportError::Mjpeg(format!("tile read error: {e}")))?;
    Ok(bytes)
}

fn decode_tile_bytes(key: MapTileKey, bytes: &[u8]) -> Result<DecodedMapTile, TransportError> {
    if bytes.len() > MAX_TILE_BYTES {
        return Err(TransportError::PayloadLimit { actual: bytes.len(), limit: MAX_TILE_BYTES });
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| TransportError::Mjpeg(format!("tile decode error: {e}")))?
        .to_rgba8();
    let width = img.width();
    let height = img.height();
    let mut rgba = img.into_raw();

    if key.dark {
        apply_dark_cockpit_map_filter(&mut rgba);
    }

    Ok(DecodedMapTile { key, width, height, rgba })
}

/// Apply an automotive low-glare dark-mode filter to an OSM tile (invert luminance + cool navy tint).
fn apply_dark_cockpit_map_filter(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        // Invert RGB, then compress contrast slightly and shift toward Ink Navy (#0F141E)
        let r = (255.0 - f32::from(px[0])) * 0.78;
        let g = (255.0 - f32::from(px[1])) * 0.82;
        let b = (255.0 - f32::from(px[2])) * 0.92;
        // Blend slightly with deep navy base so pure-white OSM roads become clean slate-blue
        let nr = (r * 0.84 + 14.0).clamp(0.0, 235.0) as u8;
        let ng = (g * 0.86 + 18.0).clamp(0.0, 240.0) as u8;
        let nb = (b * 0.92 + 28.0).clamp(0.0, 250.0) as u8;
        px[0] = nr;
        px[1] = ng;
        px[2] = nb;
    }
}

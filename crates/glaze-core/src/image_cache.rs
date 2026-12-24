//! On-disk content-hash image decode cache for image nodes (v2.8.0).
//!
//! Image nodes decode PNG, TIFF and EXR files into RGBA f32 samples. The same
//! file is often decoded again in later runs, layers, iterations or batch jobs.
//! This module stores each decoded image in a size-capped cache folder keyed by
//! the SHA-256 of the source file content. Entries are plain files, never
//! trusted blindly, and can be cleared by the user with
//! `glaze cache clear`, the `glaze_cache` MCP tool or the editor Settings panel.

use crate::error::{GlazeError, Result};
use crate::image::Image;
use crate::image_input::{LoadedImage, MAX_IMAGE_DIMENSION};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Default cache size cap in MiB (can be overridden with `GLAZE_IMAGE_CACHE_MAX_MB`).
pub const DEFAULT_IMAGE_CACHE_MAX_MB: u64 = 512;
const ENTRY_EXT: &str = "gzc";
const ENTRY_MAGIC: &[u8; 8] = b"GZIC1\0\0\0";

/// Cache folder and size cap used for one lookup or store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageCacheConfig {
    /// Cache folder.
    pub dir: PathBuf,
    /// Maximum total size of cache entries in bytes; 0 disables the disk cache.
    pub max_bytes: u64,
}

impl ImageCacheConfig {
    /// Read the cache folder and size cap from the environment and platform defaults.
    pub fn from_env() -> Self {
        Self {
            dir: default_image_cache_dir(),
            max_bytes: default_image_cache_max_bytes(),
        }
    }
}

/// Default cache folder: `GLAZE_IMAGE_CACHE_DIR` when set, otherwise the
/// platform cache folder under `glaze/image-cache`.
pub fn default_image_cache_dir() -> PathBuf {
    if let Ok(value) = std::env::var("GLAZE_IMAGE_CACHE_DIR") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let base = platform_cache_dir();
    base.join("glaze").join("image-cache")
}

fn platform_cache_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return PathBuf::from(local);
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return PathBuf::from(profile).join("AppData").join("Local");
            }
        }
        std::env::temp_dir()
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join("Library").join("Caches");
            }
        }
        std::env::temp_dir()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg);
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".cache");
            }
        }
        std::env::temp_dir()
    }
}

/// Default cache size cap in bytes: `GLAZE_IMAGE_CACHE_MAX_MB` MiB when set and
/// valid, otherwise [`DEFAULT_IMAGE_CACHE_MAX_MB`].
pub fn default_image_cache_max_bytes() -> u64 {
    let mb = std::env::var("GLAZE_IMAGE_CACHE_MAX_MB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_IMAGE_CACHE_MAX_MB);
    mb.saturating_mul(1024 * 1024)
}

/// Current state of the on-disk image cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageCacheInfo {
    /// Cache folder path.
    pub dir: String,
    /// True when the cache folder exists.
    pub exists: bool,
    /// Number of cache entries.
    pub files: usize,
    /// Total size of cache entries in bytes.
    pub bytes: u64,
    /// Configured maximum size in bytes (0 means disabled).
    pub max_bytes: u64,
    /// Configured maximum size in MiB.
    pub max_mb: u64,
}

/// Result of clearing the on-disk image cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageCacheCleared {
    /// Cache folder path.
    pub dir: String,
    /// Number of entry files removed.
    pub files_removed: usize,
    /// Bytes removed from the cache folder.
    pub bytes_removed: u64,
}

/// Metadata for one cache entry, without the pixel payload.
#[derive(Debug, Clone)]
struct EntryHeader {
    width: usize,
    height: usize,
    format: String,
    bit_depth: u8,
    sample_type: String,
    channels: u8,
    has_alpha: bool,
}

fn entry_path(dir: &Path, hash: &str) -> Result<PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GlazeError::validation(format!(
            "invalid image cache key '{hash}': expected 64 hex characters"
        )));
    }
    Ok(dir.join(format!("{hash}.{ENTRY_EXT}")))
}

fn encode_entry(loaded: &LoadedImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        64 + loaded.format.len() + loaded.sample_type.len() + loaded.image.rgba_data().len() * 16,
    );
    out.extend_from_slice(ENTRY_MAGIC);
    out.extend_from_slice(&(loaded.width as u32).to_le_bytes());
    out.extend_from_slice(&(loaded.height as u32).to_le_bytes());
    out.extend_from_slice(&(loaded.format.len() as u16).to_le_bytes());
    out.extend_from_slice(loaded.format.as_bytes());
    out.push(loaded.bit_depth);
    out.extend_from_slice(&(loaded.sample_type.len() as u16).to_le_bytes());
    out.extend_from_slice(loaded.sample_type.as_bytes());
    out.push(loaded.channels);
    out.push(if loaded.has_alpha { 1 } else { 0 });
    out.extend_from_slice(&[0u8; 4]);
    for px in loaded.image.rgba_data() {
        for c in px {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    out
}

fn decode_entry(bytes: &[u8]) -> Option<LoadedImage> {
    if bytes.len() < 8 + 4 + 4 + 2 + 2 + 2 + 2 {
        return None;
    }
    if &bytes[..8] != ENTRY_MAGIC {
        return None;
    }
    let mut pos = 8usize;
    let read_u16 = |pos: &mut usize| -> Option<u16> {
        let v = u16::from_le_bytes(bytes.get(*pos..*pos + 2)?.try_into().ok()?);
        *pos += 2;
        Some(v)
    };
    let read_u32 = |pos: &mut usize| -> Option<u32> {
        let v = u32::from_le_bytes(bytes.get(*pos..*pos + 4)?.try_into().ok()?);
        *pos += 4;
        Some(v)
    };
    let width = read_u32(&mut pos)? as usize;
    let height = read_u32(&mut pos)? as usize;
    if width == 0
        || height == 0
        || width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || width.checked_mul(height)?.checked_mul(16)? > bytes.len()
    {
        return None;
    }
    let format_len = read_u16(&mut pos)? as usize;
    let format = String::from_utf8(bytes.get(pos..pos + format_len)?.to_vec()).ok()?;
    pos += format_len;
    let bit_depth = *bytes.get(pos)?;
    pos += 1;
    let sample_len = read_u16(&mut pos)? as usize;
    let sample_type = String::from_utf8(bytes.get(pos..pos + sample_len)?.to_vec()).ok()?;
    pos += sample_len;
    let channels = *bytes.get(pos)?;
    pos += 1;
    let has_alpha = *bytes.get(pos)? != 0;
    pos += 1;
    pos += 4;
    let pixels = width * height;
    let need = pixels.checked_mul(16)?;
    if bytes.len() - pos != need {
        return None;
    }
    let header = EntryHeader {
        width,
        height,
        format,
        bit_depth,
        sample_type,
        channels,
        has_alpha,
    };
    let mut image = Image::new_rgba(header.width, header.height, [0.0, 0.0, 0.0, 1.0]);
    let data = image.rgba_data_mut();
    for (i, px) in data.iter_mut().enumerate() {
        let base = pos + i * 16;
        for (c, out) in px.iter_mut().enumerate() {
            let raw: [u8; 4] = bytes.get(base + c * 4..base + c * 4 + 4)?.try_into().ok()?;
            let v = f32::from_le_bytes(raw);
            if !v.is_finite() {
                return None;
            }
            *out = v.clamp(0.0, 1.0);
        }
    }
    Some(LoadedImage {
        image,
        width: header.width,
        height: header.height,
        format: header.format,
        bit_depth: header.bit_depth,
        sample_type: header.sample_type,
        channels: header.channels,
        has_alpha: header.has_alpha,
    })
}

/// Read a cache entry by content hash. Corrupt or unreadable entries are ignored
/// and removed.
pub fn load_cached_image(hash: &str, config: &ImageCacheConfig) -> Option<LoadedImage> {
    if config.max_bytes == 0 {
        return None;
    }
    let path = entry_path(&config.dir, hash).ok()?;
    let bytes = std::fs::read(&path).ok()?;
    match decode_entry(&bytes) {
        Some(loaded) => Some(loaded),
        None => {
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

fn list_entries(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_entry = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e == ENTRY_EXT)
            .unwrap_or(false);
        if !is_entry {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            out.push((path, meta.len(), modified));
        }
    }
    out
}

/// Total bytes of cache entries in `dir`.
fn entries_bytes(dir: &Path) -> u64 {
    list_entries(dir).iter().map(|(_, len, _)| *len).sum()
}

/// Remove the oldest entries until `incoming` more bytes fit under the cap.
fn prune_to_cap(dir: &Path, max_bytes: u64, keep: Option<&Path>) {
    let mut entries = list_entries(dir);
    let mut total: u64 = entries.iter().map(|(_, len, _)| *len).sum();
    if total <= max_bytes {
        return;
    }
    entries.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in entries {
        if total <= max_bytes {
            break;
        }
        if Some(path.as_path()) == keep {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Store one decoded image under its content hash. Returns true when an entry
/// was written. Entries larger than the cap are skipped and the newest write
/// evicts the oldest entries when needed.
pub fn store_cached_image(
    hash: &str,
    loaded: &LoadedImage,
    config: &ImageCacheConfig,
) -> Result<bool> {
    if config.max_bytes == 0 {
        return Ok(false);
    }
    let path = entry_path(&config.dir, hash)?;
    let bytes = encode_entry(loaded);
    if bytes.len() as u64 > config.max_bytes {
        return Ok(false);
    }
    std::fs::create_dir_all(&config.dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create image cache folder '{}': {e}",
            config.dir.display()
        ))
    })?;
    let tmp = config.dir.join(format!(
        "{hash}.{}.{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    {
        let mut file = std::fs::File::create(&tmp)
            .map_err(|e| GlazeError::io(format!("cannot write cache entry: {e}")))?;
        file.write_all(&bytes)
            .map_err(|e| GlazeError::io(format!("cannot write cache entry: {e}")))?;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        // Another process may have written the same entry; keep that one if valid.
        if path.is_file() {
            prune_to_cap(&config.dir, config.max_bytes, Some(&path));
            return Ok(true);
        }
        return Ok(false);
    }
    prune_to_cap(&config.dir, config.max_bytes, Some(&path));
    Ok(true)
}

/// Current on-disk cache state using the environment/platform defaults.
pub fn image_cache_info() -> Result<ImageCacheInfo> {
    let config = ImageCacheConfig::from_env();
    Ok(image_cache_info_for(&config))
}

/// Current on-disk cache state for an explicit configuration.
pub fn image_cache_info_for(config: &ImageCacheConfig) -> ImageCacheInfo {
    let entries = list_entries(&config.dir);
    ImageCacheInfo {
        dir: config.dir.display().to_string(),
        exists: config.dir.is_dir(),
        files: entries.len(),
        bytes: entries.iter().map(|(_, len, _)| *len).sum(),
        max_bytes: config.max_bytes,
        max_mb: config.max_bytes / (1024 * 1024),
    }
}

/// Clear all cached image entries under the cache folder. Creates the folder
/// again as empty so later runs can repopulate it.
pub fn clear_image_cache() -> Result<ImageCacheCleared> {
    let config = ImageCacheConfig::from_env();
    clear_image_cache_for(&config)
}

/// Clear all cached image entries for an explicit configuration.
pub fn clear_image_cache_for(config: &ImageCacheConfig) -> Result<ImageCacheCleared> {
    let dir = &config.dir;
    if !dir.exists() {
        return Ok(ImageCacheCleared {
            dir: dir.display().to_string(),
            files_removed: 0,
            bytes_removed: 0,
        });
    }
    let before = list_entries(dir);
    let files_removed = before.len();
    let bytes_removed = before.iter().map(|(_, len, _)| *len).sum();
    std::fs::remove_dir_all(dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot clear image cache folder '{}': {e}",
            dir.display()
        ))
    })?;
    std::fs::create_dir_all(dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot recreate image cache folder '{}': {e}",
            dir.display()
        ))
    })?;
    Ok(ImageCacheCleared {
        dir: dir.display().to_string(),
        files_removed,
        bytes_removed,
    })
}

/// Total cached bytes for `config` (used by callers that only need the size).
pub fn cached_image_bytes(config: &ImageCacheConfig) -> u64 {
    entries_bytes(&config.dir)
}

// ---- SHA-256 content hash ---------------------------------------------------

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Streaming SHA-256 hasher used for content-addressed cache keys.
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// Start a new SHA-256 hash.
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buffer_len: 0,
            total_len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    /// Feed bytes into the hash.
    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            data = &data[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffer_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().unwrap();
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    /// Finish and return the 32-byte digest.
    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        let mut pad = Vec::with_capacity(72);
        pad.push(0x80);
        while (self.buffer_len + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bit_len.to_be_bytes());
        let total = self.total_len;
        self.update(&pad);
        self.total_len = total;
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    /// Finish and return the lowercase hex digest.
    pub fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut out = String::with_capacity(64);
        for b in digest {
            out.push_str(&format!("{b:02x}"));
        }
        out
    }
}

/// SHA-256 of a file's content as lowercase hex, streamed in 64 KiB blocks.
pub fn sha256_file_hex(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| GlazeError::io(format!("cannot read image '{}': {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| GlazeError::io(format!("cannot read image '{}': {e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

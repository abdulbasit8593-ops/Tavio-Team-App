//! The small picture of a take (`docs/v2/LAPTOP.md`, "Files on the laptop"): a WebP, its long side at most 512 px. Of a
//! picture it is made here; of a video the web view draws one frame and hands it in, and this file checks it. Also the
//! one fact of a video the web view cannot tell: whether it has sound.

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use image::{DynamicImage, ImageFormat};

/// The long side of a small picture, in pixels.
pub const POSTER_SIDE: u32 = 512;
/// The largest small picture the team server takes.
pub const POSTER_MAX_BYTES: usize = 200 * 1000;

/// A picture's own size and its small picture.
pub struct PictureFacts {
    pub width: u32,
    pub height: u32,
    pub poster: Vec<u8>,
}

fn webp_of(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut Cursor::new(&mut out), ImageFormat::WebP).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Reads the picture at `path` and makes its small picture. The `image` crate writes WebP without loss, so a busy
/// photograph can come out above the server's limit: it is then made with fewer colour steps, and after that smaller,
/// until it fits.
pub fn picture_poster(path: &Path) -> Result<PictureFacts, String> {
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
    let img = reader.decode().map_err(|e| e.to_string())?;
    let (width, height) = (img.width(), img.height());
    if width == 0 || height == 0 {
        return Err("the picture has no size".to_string());
    }
    for side in [POSTER_SIDE, 384, 256, 160] {
        let small = if width.max(height) > side { img.thumbnail(side, side) } else { img.clone() };
        let poster = webp_of(&small)?;
        if poster.len() <= POSTER_MAX_BYTES {
            return Ok(PictureFacts { width, height, poster });
        }
        // 64 steps a colour: the eye sees no difference at this size, and the file is far smaller
        let mut rgb = small.to_rgb8();
        for b in rgb.iter_mut() {
            *b = (*b & 0xfc) | (*b >> 6);
        }
        let poster = webp_of(&DynamicImage::ImageRgb8(rgb))?;
        if poster.len() <= POSTER_MAX_BYTES {
            return Ok(PictureFacts { width, height, poster });
        }
    }
    Err("the small picture could not be made small enough".to_string())
}

/// Whether `bytes` are a WebP the server takes as a small picture: the type by its first bytes, the size limit, and
/// that it can be read. Its size in pixels.
pub fn check_poster(bytes: &[u8]) -> Result<(u32, u32), String> {
    if !(bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP") {
        return Err("the small picture is not a WebP".to_string());
    }
    if bytes.len() > POSTER_MAX_BYTES {
        return Err("the small picture is too large".to_string());
    }
    let img = image::load_from_memory_with_format(bytes, ImageFormat::WebP).map_err(|e| e.to_string())?;
    Ok((img.width(), img.height()))
}

/// Whether the MP4 at `path` has a sound track: its `moov` box holds a track whose handler is `soun`. `None` when the
/// file is no MP4 this small reader understands (the caller then goes by what was asked for).
pub fn mp4_has_audio(path: &Path) -> Option<bool> {
    /// A `moov` box larger than this is not read.
    const MOOV_MAX: u64 = 64 * 1024 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head[..8]).ok()?;
        let mut size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let mut header = 8u64;
        if size == 1 {
            f.read_exact(&mut head[8..16]).ok()?;
            size = u64::from_be_bytes([head[8], head[9], head[10], head[11], head[12], head[13], head[14], head[15]]);
            header = 16;
        } else if size == 0 {
            size = len - at;
        }
        if size < header {
            return None;
        }
        if &head[4..8] == b"moov" {
            let body = (size - header).min(MOOV_MAX);
            let mut moov = vec![0u8; usize::try_from(body).ok()?];
            f.read_exact(&mut moov).ok()?;
            // a handler box: `hdlr`, 4 bytes of version and flags, 4 bytes left empty, then the handler's type
            let found = moov.windows(4).enumerate().any(|(i, w)| w == b"hdlr" && moov.get(i + 12..i + 16) == Some(b"soun".as_slice()));
            return Some(found);
        }
        at = at.checked_add(size)?;
    }
    None
}

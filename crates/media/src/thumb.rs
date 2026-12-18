//! ThumbHash: the tiny blurred stand-in a tile shows until its poster file is there. One function, used by the server's
//! processing step and by the development seed.

use std::path::Path;

/// The picture is shrunk to fit this square before it is hashed (ThumbHash needs at most 100 x 100).
pub const THUMBHASH_SIDE: u32 = 100;

/// The ThumbHash of the picture at `path` (WebP, PNG or JPEG), shrunk to fit 100 x 100 first (never enlarged).
pub fn thumbhash_of(path: &Path) -> Result<Vec<u8>, String> {
    let mut img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if img.width() > THUMBHASH_SIDE || img.height() > THUMBHASH_SIDE {
        img = img.thumbnail(THUMBHASH_SIDE, THUMBHASH_SIDE);
    }
    let rgba = img.to_rgba8();
    Ok(thumbhash::rgba_to_thumb_hash(rgba.width() as usize, rgba.height() as usize, rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gives_a_short_hash_and_a_broken_one_an_error() {
        let dir = tempfile::Builder::new().prefix("thumb test ").tempdir().unwrap();
        let png = dir.path().join("big.png");
        image::RgbaImage::from_fn(640, 360, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255])).save(&png).unwrap();
        let h = thumbhash_of(&png).unwrap();
        assert!(!h.is_empty() && h.len() <= 28, "{h:?}");
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, b"not a picture").unwrap();
        assert!(thumbhash_of(&bad).is_err());
        assert!(thumbhash_of(&dir.path().join("missing.png")).is_err());
    }
}

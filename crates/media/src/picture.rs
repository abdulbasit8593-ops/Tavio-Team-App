//! Reading a picture: its size from its first bytes, and its small WebP picture.
//!
//! It lives in this crate, and what it offers is not generic, on purpose. The picture decoders are generic code,
//! which the compiler builds in the crate that uses it; this crate is built optimised in debug builds too (the
//! workspace's `Cargo.toml`), so a test build decodes a picture about as fast as the app people get. Decoded from an
//! unoptimised crate, one large picture took some ten seconds.

use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

/// Why a picture could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureError {
    /// The file could not be opened.
    Open,
    /// It is not a picture this app can read (PNG, JPEG or WebP), or it is damaged.
    Read,
}

/// A picture's size as it is shown, and its small picture.
pub struct SmallPicture {
    pub width: u32,
    pub height: u32,
    /// A WebP, its long side at most the side asked for, the same way up as the picture is shown.
    pub webp: Vec<u8>,
}

/// Whether a picture's stored turn stands it on its side, so that its width and height change places when it is shown.
fn on_its_side(turn: Orientation) -> bool {
    matches!(turn, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
}

/// The decoder of a picture, told by its first bytes (never by its name): the picture's facts are read, nothing more.
fn decoder_of<'a, R: BufRead + Seek + 'a>(source: R) -> Result<impl ImageDecoder + 'a, PictureError> {
    let reader = ImageReader::new(source).with_guessed_format().map_err(|_| PictureError::Read)?;
    reader.into_decoder().map_err(|_| PictureError::Read)
}

fn size_from<R: BufRead + Seek>(source: R) -> Result<(u32, u32), PictureError> {
    let mut decoder = decoder_of(source)?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 {
        return Err(PictureError::Read);
    }
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Ok(if on_its_side(turn) { (h, w) } else { (w, h) })
}

fn small_from<R: BufRead + Seek>(source: R, side: u32) -> Result<SmallPicture, PictureError> {
    let mut decoder = decoder_of(source)?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let img = DynamicImage::from_decoder(decoder).map_err(|_| PictureError::Read)?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err(PictureError::Read);
    }
    let mut small = if w.max(h) > side { img.thumbnail(side, side) } else { img };
    small.apply_orientation(turn);
    let mut webp = Vec::new();
    DynamicImage::ImageRgba8(small.to_rgba8()).write_to(&mut Cursor::new(&mut webp), ImageFormat::WebP).map_err(|_| PictureError::Read)?;
    let (width, height) = if on_its_side(turn) { (h, w) } else { (w, h) };
    Ok(SmallPicture { width, height, webp })
}

fn opened(path: &Path) -> Result<BufReader<std::fs::File>, PictureError> {
    std::fs::File::open(path).map(BufReader::new).map_err(|_| PictureError::Open)
}

/// The size of the picture at `path` as it is shown (a photograph's stored turn is applied), from its first bytes:
/// nothing is decoded, so this takes no time also for a very large picture.
pub fn picture_size(path: &Path) -> Result<(u32, u32), PictureError> {
    size_from(opened(path)?)
}

/// `picture_size` for a picture held in memory.
pub fn picture_size_of(bytes: &[u8]) -> Result<(u32, u32), PictureError> {
    size_from(Cursor::new(bytes))
}

/// The small WebP picture of the picture at `path` (its long side at most `side`, never enlarged), with the
/// picture's own size. This decodes the whole picture.
pub fn small_picture(path: &Path, side: u32) -> Result<SmallPicture, PictureError> {
    small_from(opened(path)?, side)
}

/// `small_picture` for a picture held in memory.
pub fn small_picture_of(bytes: &[u8], side: u32) -> Result<SmallPicture, PictureError> {
    small_from(Cursor::new(bytes), side)
}

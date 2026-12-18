//! Contact sheets: about 12 finished videos per JPEG, three frames of each (near the start, the middle and near the end),
//! each labelled with its short id and row key, so a person or Claude can look over a whole batch in a few pictures.
//! A finished picture is on the sheet once, as wide as the three frames. The frames come from the items' own files on
//! this laptop (making happens here, so the full files are in the project's folder; the open app says where each one
//! is), cut with ffmpeg straight to raw RGB at the cell's size; the sheet is put together and written with the `image`
//! crate. The files are only read.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use image::codecs::jpeg::JpegEncoder;
use image::{Rgb, RgbImage};

use crate::files::parallel;
use crate::font;
use crate::Fail;

/// One finished video or picture on a sheet.
#[derive(Clone, Debug)]
pub struct Item {
    pub short: String,
    pub key: String,
    /// The item's own file on this laptop, in its project's folder. It is only read.
    pub file: PathBuf,
    pub duration_s: f64,
    pub w: u32,
    pub h: u32,
}

impl Item {
    /// The demuxer of a picture's file, by its type; `None` for a video.
    fn picture(&self) -> Option<&'static str> {
        match self.file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
            Some("png") => Some("png_pipe"),
            Some("jpg") => Some("jpeg_pipe"),
            Some("webp") => Some("webp_pipe"),
            _ => None,
        }
    }
}

/// The widest a sheet gets; a picture this size is read at full detail.
const MAX_WIDTH: u32 = 1600;
/// The area of one frame in pixels (about 141 x 251 for 9:16).
const FRAME_AREA: f64 = 36_000.0;
const MARGIN: u32 = 10;
const GAP: u32 = 10;
const FRAME_GAP: u32 = 4;
const SCALE: u32 = 3;
const BACKGROUND: Rgb<u8> = Rgb([20, 20, 20]);
const LABEL: Rgb<u8> = Rgb([240, 240, 240]);
const HEADER: Rgb<u8> = Rgb([200, 255, 80]);
const MISSING: Rgb<u8> = Rgb([60, 60, 60]);
/// The demuxer is named, never guessed from the file: a video's own file is an MP4 (a picture's is named by its type).
const MP4: &str = "mov,mp4,m4a,3gp,3g2,mj2";

pub fn ffmpeg() -> String {
    std::env::var("TAKES_FFMPEG").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "ffmpeg".to_string())
}

fn ffprobe() -> String {
    std::env::var("TAKES_FFPROBE").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "ffprobe".to_string())
}

/// `Err` with the fix when ffmpeg does not run.
pub fn check_ffmpeg() -> Result<(), Fail> {
    let ok = Command::new(ffmpeg()).arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(Fail("ffmpeg was not found. Install it, or set TAKES_FFMPEG to the path of ffmpeg.exe.".into()))
    }
}

/// The length of a video file in seconds, from ffprobe; 0 when it cannot tell.
fn probe_seconds(file: &Path) -> f64 {
    let out = Command::new(ffprobe())
        .args(["-v", "error", "-protocol_whitelist", "file", "-f", MP4, "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(file)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok()).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0)
}

/// One frame at `t` seconds of a file read as `demuxer` (a picture has one frame, at 0), scaled to fit `w` x `h` and
/// padded to exactly that size, as raw RGB; `None` when ffmpeg gives nothing (a time past the end, a broken file).
fn frame(file: &Path, demuxer: &str, t: f64, w: u32, h: u32) -> Option<RgbImage> {
    let vf = format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x141414");
    let out = Command::new(ffmpeg())
        .args(["-v", "error", "-nostdin", "-ss", &format!("{t:.3}"), "-protocol_whitelist", "file", "-f", demuxer, "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() != (w * h * 3) as usize {
        return None;
    }
    RgbImage::from_raw(w, h, out.stdout)
}

/// Three moments of a video `d` seconds long.
fn moments(d: f64) -> [f64; 3] {
    if d <= 0.3 {
        return [0.0, 0.0, 0.0];
    }
    let last = (d - 0.25).max(0.0);
    [(d * 0.05).min(last), (d * 0.5).min(last), (d * 0.95).min(last)]
}

/// The frame box for videos of this shape: about `FRAME_AREA` pixels, even sides.
fn frame_box(w: u32, h: u32) -> (u32, u32) {
    let aspect = if w > 0 && h > 0 { f64::from(w) / f64::from(h) } else { 9.0 / 16.0 };
    let even = |x: f64| ((x / 2.0).round() as u32 * 2).max(16);
    (even((FRAME_AREA * aspect).sqrt()), even((FRAME_AREA / aspect).sqrt()))
}

/// The most common shape among the items.
fn common_shape(items: &[Item]) -> (u32, u32) {
    let mut counts: Vec<((u32, u32), usize)> = Vec::new();
    for it in items {
        let g = gcd(it.w, it.h).max(1);
        let shape = (it.w / g, it.h / g);
        match counts.iter_mut().find(|(s, _)| *s == shape) {
            Some((_, n)) => *n += 1,
            None => counts.push((shape, 1)),
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(s, _)| s).filter(|(w, h)| *w > 0 && *h > 0).unwrap_or((9, 16))
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn fill(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: Rgb<u8>) {
    for py in y..(y + h).min(img.height()) {
        for px in x..(x + w).min(img.width()) {
            img.put_pixel(px, py, color);
        }
    }
}

/// Makes the sheets of `items` (in their order, `per` to a sheet) as `<out>/<batch>-01.jpg`, ... and returns their paths.
/// Every frame is cut from the item's own file, which is only read.
pub fn make(batch: &str, items: &[Item], per: usize, out: &Path) -> Result<Vec<PathBuf>, Fail> {
    check_ffmpeg()?;
    std::fs::create_dir_all(out).map_err(|e| Fail(format!("Cannot make the folder {}: {e}", out.display())))?;
    let per = per.max(1);
    let (sw, sh) = common_shape(items);
    let (fw, fh) = frame_box(sw, sh);
    let label_h = font::height(SCALE) + 8;
    let cell_w = 3 * fw + 2 * FRAME_GAP;
    let cell_h = label_h + fh;
    let cols = (((MAX_WIDTH - 2 * MARGIN + GAP) / (cell_w + GAP)).max(1) as usize).min(per);
    let header_h = font::height(SCALE) + 12;
    let sheets = items.len().div_ceil(per);
    let mut paths = Vec::new();
    for (n, group) in items.chunks(per).enumerate() {
        // three frames of each video; a picture once, as wide as the three
        let frames: Vec<[Option<RgbImage>; 3]> = parallel(group.len(), |i| {
            let file = &group[i].file;
            match group[i].picture() {
                Some(demuxer) => [frame(file, demuxer, 0.0, cell_w, fh), None, None],
                None => {
                    let d = if group[i].duration_s > 0.0 { group[i].duration_s } else { probe_seconds(file) };
                    let [a, b, c] = moments(d);
                    [frame(file, MP4, a, fw, fh), frame(file, MP4, b, fw, fh), frame(file, MP4, c, fw, fh)]
                }
            }
        });
        // a last sheet with fewer items is no wider than it needs to be
        let cols = cols.min(group.len()).max(1);
        let rows = group.len().div_ceil(cols) as u32;
        let width = 2 * MARGIN + cols as u32 * cell_w + (cols as u32 - 1) * GAP;
        let height = header_h + MARGIN + rows * cell_h + rows.saturating_sub(1) * GAP + MARGIN;
        let mut img = RgbImage::from_pixel(width, height, BACKGROUND);
        let first = n * per + 1;
        let title = format!("{batch}  sheet {}/{sheets}  items {first}-{}", n + 1, first + group.len() - 1);
        font::draw(&mut img, MARGIN, 8, &font::fit(&title, SCALE, width - 2 * MARGIN), SCALE, HEADER);
        for (i, (it, shots)) in group.iter().zip(frames.iter()).enumerate() {
            let col = (i % cols) as u32;
            let row = (i / cols) as u32;
            let x = MARGIN + col * (cell_w + GAP);
            let y = header_h + MARGIN + row * (cell_h + GAP);
            let label = if it.key.is_empty() { it.short.clone() } else { format!("{} {}", it.short, it.key) };
            font::draw(&mut img, x, y + 2, &font::fit(&label, SCALE, cell_w), SCALE, LABEL);
            // a picture has one place, the whole cell wide
            let (places, place_w) = if it.picture().is_some() { (1, cell_w) } else { (3, fw) };
            for (k, shot) in shots.iter().take(places).enumerate() {
                let fx = x + k as u32 * (fw + FRAME_GAP);
                let fy = y + label_h;
                match shot {
                    Some(f) => image::imageops::overlay(&mut img, f, i64::from(fx), i64::from(fy)),
                    None => {
                        fill(&mut img, fx, fy, place_w, fh, MISSING);
                        font::draw(&mut img, fx + 6, fy + 6, "no frame", 2, LABEL);
                    }
                }
            }
        }
        let path = out.join(format!("{batch}-{:02}.jpg", n + 1));
        let file = std::fs::File::create(&path).map_err(|e| Fail(format!("Cannot write {}: {e}", path.display())))?;
        let mut writer = std::io::BufWriter::new(file);
        img.write_with_encoder(JpegEncoder::new_with_quality(&mut writer, 85)).map_err(|e| Fail(format!("Cannot write {}: {e}", path.display())))?;
        paths.push(std::path::absolute(&path).unwrap_or(path));
    }
    Ok(paths)
}

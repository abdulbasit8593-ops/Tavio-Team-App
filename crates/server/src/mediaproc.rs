//! ffprobe and ffmpeg, run as child processes with an argument array (never a shell) and a time limit.
//!
//! Files that editors upload are not trusted. ffmpeg can read other files, and the network, from inside a file that
//! says so (a concat script, a playlist), so every call passes `-protocol_whitelist file` and forces the demuxer from
//! the file's extension: a `.png` that is really a playlist is just a broken picture.
//!
//! At most `TOOL_JOBS` tools run at once in the whole process (each ffmpeg run can use every core); the wait for a slot
//! does not count against a run's time limit.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::Config;

/// A tool that has not finished by now is killed.
pub const TOOL_LIMIT: Duration = Duration::from_secs(60);

/// An ffmpeg run of the processing step (proxy, preview, poster) that has not finished by now is killed.
pub const ENCODE_LIMIT: Duration = Duration::from_secs(5 * 60);

/// How many ffmpeg / ffprobe runs may go at once in this server process.
pub const TOOL_JOBS: usize = 2;

static TOOL_SLOTS: Semaphore = Semaphore::const_new(TOOL_JOBS);

/// The preview's short side, in pixels.
pub const PREVIEW_SHORT_SIDE: u32 = 360;

/// The poster's long side, in pixels.
pub const POSTER_LONG_SIDE: u32 = 480;

/// The long side of the picture made to look at from a result picture, in pixels; a smaller picture keeps its size.
pub const PICTURE_LONG_SIDE: u32 = 2048;

/// What ffprobe reports. A file it cannot read has no `Probe` at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub has_audio: bool,
    pub has_video: bool,
}

/// The demuxer to force for a file with this (lower case) extension; `None` for an extension that is not a reference
/// or media type the server handles.
pub fn demuxer_for(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" | "jpg" | "jpeg" | "webp" => "image2",
        "mp4" | "mov" | "m4a" => "mov,mp4,m4a,3gp,3g2,mj2",
        "webm" => "matroska,webm",
        "mp3" => "mp3",
        "wav" => "wav",
        _ => return None,
    })
}

fn demuxer_of(path: &Path) -> Result<&'static str, ToolError> {
    let ext = path.extension().and_then(OsStr::to_str).unwrap_or("");
    demuxer_for(ext).ok_or_else(|| ToolError::Failed(format!("no demuxer is allowed for .{ext} files")))
}

/// Why a tool run gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    /// The program could not be started (not there, not a program, no permission) or waited for: the server's fault,
    /// never the file's.
    Start(String),
    /// It ran and failed, with its own words (for example a file it cannot read), or the file was refused before it ran.
    Failed(String),
    /// It ran past its time limit and was killed.
    TimedOut(String),
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolError::Start(m) | ToolError::Failed(m) | ToolError::TimedOut(m) => f.write_str(m),
        }
    }
}

impl From<ToolError> for String {
    fn from(e: ToolError) -> String {
        e.to_string()
    }
}

/// Runs `program` and returns its standard output (at most 1 MiB of it). An exit code other than 0 is an error that
/// carries the tool's own words; a tool still running after `limit` is killed and is an error too. Waits for one of the
/// `TOOL_JOBS` slots first; the time limit starts once the tool does. Dropping the future kills the tool.
pub async fn run_tool<I, S>(program: &str, args: I, limit: Duration) -> Result<Vec<u8>, ToolError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    const KEEP: u64 = 1024 * 1024;
    let _slot = TOOL_SLOTS.acquire().await.map_err(|_| ToolError::Start(format!("could not wait for a turn to run {program}")))?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| ToolError::Start(format!("could not start {program}: {e}")))?;
    let mut out = child.stdout.take().expect("stdout is piped");
    let mut err = child.stderr.take().expect("stderr is piped");
    let work = async {
        let read_out = async {
            let mut buf = Vec::new();
            let _ = (&mut out).take(KEEP).read_to_end(&mut buf).await;
            // the rest is dropped with the pipe
            buf
        };
        let read_err = async {
            let mut buf = Vec::new();
            let _ = (&mut err).take(KEEP).read_to_end(&mut buf).await;
            buf
        };
        let (stdout, stderr, status) = tokio::join!(read_out, read_err, child.wait());
        (stdout, stderr, status)
    };
    match tokio::time::timeout(limit, work).await {
        Ok((stdout, stderr, status)) => {
            let status = status.map_err(|e| ToolError::Start(format!("could not wait for {program}: {e}")))?;
            if status.success() {
                Ok(stdout)
            } else {
                Err(ToolError::Failed(format!("{program} failed: {}", String::from_utf8_lossy(&stderr).trim())))
            }
        }
        Err(_) => {
            let _ = child.kill().await;
            Err(ToolError::TimedOut(format!("{program} took too long and was stopped")))
        }
    }
}

/// Width, height, length and streams of the file at `path`, whose extension picks the demuxer.
pub async fn probe(cfg: &Config, path: &Path) -> Result<Probe, ToolError> {
    let demuxer = demuxer_of(path)?;
    let args: Vec<&OsStr> = vec![
        "-v".as_ref(),
        "error".as_ref(),
        "-protocol_whitelist".as_ref(),
        "file".as_ref(),
        "-f".as_ref(),
        demuxer.as_ref(),
        "-print_format".as_ref(),
        "json".as_ref(),
        "-show_format".as_ref(),
        "-show_streams".as_ref(),
        path.as_os_str(),
    ];
    let json = run_tool(&cfg.ffprobe, args, TOOL_LIMIT).await?;
    parse_probe(&json).map_err(ToolError::Failed)
}

/// Checks once, before the server starts, that ffmpeg and ffprobe run (`-version`). The error is one line that names the
/// tool and the setting to fix.
pub async fn check_tools(cfg: &Config) -> Result<(), String> {
    for (name, program, variable) in [("ffmpeg", &cfg.ffmpeg, "TAKES_FFMPEG"), ("ffprobe", &cfg.ffprobe, "TAKES_FFPROBE")] {
        if let Err(e) = run_tool(program, ["-version"], TOOL_LIMIT).await {
            let words = e.to_string();
            let first = words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no answer");
            return Err(format!("{name} does not run ({first}); install it or set {variable} to its path"));
        }
    }
    Ok(())
}

fn parse_probe(json: &[u8]) -> Result<Probe, String> {
    let v: Value = serde_json::from_slice(json).map_err(|e| format!("ffprobe answered with something that is not JSON: {e}"))?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let of = |kind: &str| streams.iter().find(|s| s["codec_type"] == kind);
    let video = of("video");
    let size = |key: &str| video.and_then(|s| s[key].as_u64()).unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    let seconds = v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
    Ok(Probe {
        width: size("width"),
        height: size("height"),
        duration_ms: (seconds * 1000.0).round().min(f64::from(u32::MAX)) as u32,
        has_audio: of("audio").is_some(),
        has_video: video.is_some(),
    })
}

/// One frame of the file at `path` as a WebP at `out`, its long side at most 384 px. `out` must end in `.webp`.
pub async fn ref_thumb(cfg: &Config, path: &Path, out: &Path) -> Result<(), ToolError> {
    let demuxer = demuxer_of(path)?;
    let args: Vec<&OsStr> = vec![
        "-v".as_ref(),
        "error".as_ref(),
        "-nostdin".as_ref(),
        "-protocol_whitelist".as_ref(),
        "file".as_ref(),
        "-f".as_ref(),
        demuxer.as_ref(),
        "-i".as_ref(),
        path.as_os_str(),
        "-frames:v".as_ref(),
        "1".as_ref(),
        "-vf".as_ref(),
        "scale=384:384:force_original_aspect_ratio=decrease".as_ref(),
        "-c:v".as_ref(),
        "libwebp".as_ref(),
        "-quality".as_ref(),
        "78".as_ref(),
        "-y".as_ref(),
        out.as_os_str(),
    ];
    run_tool(&cfg.ffmpeg, args, TOOL_LIMIT).await.map(|_| ())
}

/// A reference's compressed picture: both sides at most 1024 px, the shape kept, a smaller picture never enlarged.
const REF_PREVIEW_SCALE: &str = "scale=w='min(1024,iw)':h='min(1024,ih)':force_original_aspect_ratio=decrease";

/// One frame of the file at `path` (a picture itself, or a video's first frame) as a JPEG at `out`: its long side at
/// most 1024 px, quality about 80. A file without a picture in it (a sound) is an error. `out` must end in `.jpg`.
pub async fn ref_preview(cfg: &Config, path: &Path, out: &Path) -> Result<(), ToolError> {
    let mut args = input_args(path, None)?;
    push_all(&mut args, &["-frames:v", "1", "-vf", REF_PREVIEW_SCALE, "-c:v", "mjpeg", "-q:v", "4", "-pix_fmt", "yuvj420p", "-y"]);
    args.push(out.as_os_str().to_owned());
    run_tool(&cfg.ffmpeg, &args, TOOL_LIMIT).await.map(|_| ())
}

/// The size the processing step makes the hover preview: short side 360, the other side scaled and rounded to an even
/// number.
pub fn preview_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let k = f64::from(PREVIEW_SHORT_SIDE) / f64::from(w.min(h));
    (even(f64::from(w) * k), even(f64::from(h) * k))
}

/// The size of the poster: long side 480, the other side scaled and rounded to an even number.
pub fn poster_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let k = f64::from(POSTER_LONG_SIDE) / f64::from(w.max(h));
    (even(f64::from(w) * k), even(f64::from(h) * k))
}

/// The size of a result picture's file to look at: the picture's own size, or scaled down so its long side is
/// `PICTURE_LONG_SIDE`. Never enlarged, never a zero side.
pub fn picture_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    if w.max(h) <= PICTURE_LONG_SIDE {
        return (w, h);
    }
    let k = f64::from(PICTURE_LONG_SIDE) / f64::from(w.max(h));
    let side = |x: u32| ((f64::from(x) * k).round() as u32).max(1);
    (side(w), side(h))
}

/// `x` rounded to the nearest even number, at least 2 (H.264 in 4:2:0 needs even sides).
fn even(x: f64) -> u32 {
    ((x / 2.0).round() * 2.0).clamp(2.0, f64::from(u32::MAX - 1)) as u32
}

/// True when the MP4's top-level `moov` box comes before its `mdat` box (the index first, so a player can start before
/// the whole file is in).
pub fn faststart(bytes: &[u8]) -> bool {
    let (mut pos, mut moov, mut mdat) = (0usize, None, None);
    while pos + 8 <= bytes.len() {
        let mut size = u64::from(u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]));
        let kind = &bytes[pos + 4..pos + 8];
        if size == 1 {
            if pos + 16 > bytes.len() {
                break;
            }
            let mut big = [0u8; 8];
            big.copy_from_slice(&bytes[pos + 8..pos + 16]);
            size = u64::from_be_bytes(big);
        } else if size == 0 {
            size = (bytes.len() - pos) as u64;
        }
        if kind == b"moov" && moov.is_none() {
            moov = Some(pos);
        }
        if kind == b"mdat" && mdat.is_none() {
            mdat = Some(pos);
        }
        if (moov.is_some() && mdat.is_some()) || size < 8 {
            break;
        }
        match usize::try_from(size).ok().and_then(|n| pos.checked_add(n)) {
            Some(next) => pos = next,
            None => break,
        }
    }
    matches!((moov, mdat), (Some(a), Some(b)) if a < b)
}

/// What the processing step made from a result, all inside its work folder.
#[derive(Clone, Debug)]
pub struct Processed {
    /// The proxy's own probe: the size, length and sound the generation is shown with.
    pub probe: Probe,
    /// `<work>/proxy.mp4`: H.264 at the original's size, 30 fps, a keyframe every second, sound only when asked for.
    pub proxy: PathBuf,
    /// `<work>/preview.mp4`: the silent 360p hover preview.
    pub preview: PathBuf,
    /// `<work>/poster.webp`: one frame, long side 480.
    pub poster: PathBuf,
    pub poster_size: (u32, u32),
    /// The poster's ThumbHash.
    pub thumbhash: Vec<u8>,
}

/// The input part of an ffmpeg call on a file the server holds: only local files, the demuxer forced from the extension.
fn input_args(path: &Path, seek: Option<f64>) -> Result<Vec<OsString>, ToolError> {
    let demuxer = demuxer_of(path)?;
    let mut args: Vec<OsString> = ["-v", "error", "-nostdin"].iter().map(OsString::from).collect();
    if let Some(at) = seek {
        args.push("-ss".into());
        args.push(format!("{at:.3}").into());
    }
    for a in ["-protocol_whitelist", "file", "-f", demuxer, "-i"] {
        args.push(a.into());
    }
    args.push(path.as_os_str().to_owned());
    Ok(args)
}

fn push_all(args: &mut Vec<OsString>, more: &[&str]) {
    args.extend(more.iter().map(OsString::from));
}

/// The proxy's sides rounded down to even numbers (H.264 in 4:2:0 needs them); nothing changes for even sizes.
pub const EVEN_SIZE: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

/// Why `process` made nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessError {
    /// The result is not a video ffmpeg can read (no video stream, a broken file, a run past `ENCODE_LIMIT`).
    Unreadable(String),
    /// The server could not run its tools (ffmpeg or ffprobe would not start): not the video's fault.
    Server(String),
}

impl std::fmt::Display for ProcessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProcessError::Unreadable(m) | ProcessError::Server(m) => f.write_str(m),
        }
    }
}

impl From<ToolError> for ProcessError {
    fn from(e: ToolError) -> ProcessError {
        match e {
            ToolError::Start(m) => ProcessError::Server(m),
            ToolError::Failed(m) | ToolError::TimedOut(m) => ProcessError::Unreadable(m),
        }
    }
}

/// Makes the proxy, the hover preview, the poster and its ThumbHash from the provider's `original` (an `.mp4`), in the
/// folder `work`. The proxy has sound when `want_audio` and the original has some, and even sides (`EVEN_SIZE`). An
/// original without a video stream, one ffmpeg cannot read, or a run longer than `ENCODE_LIMIT` is `Unreadable`; a tool
/// that cannot be started is `Server`.
pub async fn process(cfg: &Config, original: &Path, work: &Path, want_audio: bool) -> Result<Processed, ProcessError> {
    let source = probe(cfg, original).await?;
    if !source.has_video || source.width == 0 || source.height == 0 {
        return Err(ProcessError::Unreadable("the result has no video stream".to_string()));
    }
    let proxy = work.join("proxy.mp4");
    let preview = work.join("preview.mp4");
    let poster = work.join("poster.webp");

    let mut args = input_args(original, None)?;
    push_all(&mut args, &["-vf", EVEN_SIZE]);
    push_all(&mut args, &["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-r", "30", "-g", "30"]);
    if want_audio && source.has_audio {
        push_all(&mut args, &["-c:a", "aac", "-b:a", "128k"]);
    } else {
        push_all(&mut args, &["-an"]);
    }
    push_all(&mut args, &["-movflags", "+faststart", "-y"]);
    args.push(proxy.as_os_str().to_owned());
    run_tool(&cfg.ffmpeg, &args, ENCODE_LIMIT).await?;
    let made = probe(cfg, &proxy).await?;
    if !made.has_video || made.width == 0 || made.height == 0 {
        return Err(ProcessError::Unreadable("the proxy has no video stream".to_string()));
    }

    let (pw, ph) = preview_size(made.width, made.height);
    let mut args = input_args(&proxy, None)?;
    let scale = format!("scale={pw}:{ph}");
    push_all(&mut args, &["-an", "-vf", &scale]);
    push_all(&mut args, &["-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p", "-g", "15", "-movflags", "+faststart", "-y"]);
    args.push(preview.as_os_str().to_owned());
    run_tool(&cfg.ffmpeg, &args, ENCODE_LIMIT).await?;

    let (qw, qh) = poster_size(made.width, made.height);
    let at = (f64::from(made.duration_ms) / 2000.0).min(1.0);
    let mut args = input_args(&proxy, Some(at))?;
    let scale = format!("scale={qw}:{qh}");
    push_all(&mut args, &["-frames:v", "1", "-vf", &scale, "-c:v", "libwebp", "-quality", "78", "-y"]);
    args.push(poster.as_os_str().to_owned());
    run_tool(&cfg.ffmpeg, &args, ENCODE_LIMIT).await?;

    let at_poster = poster.clone();
    let thumbhash = tokio::task::spawn_blocking(move || takes_media::thumbhash_of(&at_poster))
        .await
        .map_err(|e| ProcessError::Server(format!("the ThumbHash could not be made: {e}")))?
        .map_err(ProcessError::Unreadable)?;
    Ok(Processed { probe: made, proxy, preview, poster, poster_size: (qw, qh), thumbhash })
}

/// What the processing step made from a result picture, all inside its work folder.
#[derive(Clone, Debug)]
pub struct ProcessedPicture {
    /// The original's own size.
    pub width: u32,
    pub height: u32,
    /// `<work>/picture.webp`: the picture to look at (`picture_size`).
    pub picture: PathBuf,
    pub picture_size: (u32, u32),
    /// `<work>/poster.webp`: the tile's picture, long side 480.
    pub poster: PathBuf,
    pub poster_size: (u32, u32),
    /// The poster's ThumbHash.
    pub thumbhash: Vec<u8>,
}

/// One WebP of the picture at `source` scaled to `size`, at `out` (which must end in `.webp`).
async fn webp_of(cfg: &Config, source: &Path, size: (u32, u32), quality: &str, out: &Path) -> Result<(), ToolError> {
    let mut args = input_args(source, None)?;
    let scale = format!("scale={}:{}", size.0, size.1);
    push_all(&mut args, &["-frames:v", "1", "-vf", &scale, "-c:v", "libwebp", "-quality", quality, "-y"]);
    args.push(out.as_os_str().to_owned());
    run_tool(&cfg.ffmpeg, &args, ENCODE_LIMIT).await.map(|_| ())
}

/// Makes the picture to look at, the poster and its ThumbHash from the provider's `original` picture (a `.png`,
/// `.jpg` or `.webp`), in the folder `work`. A file ffmpeg cannot read as a picture is `Unreadable`; a tool that cannot
/// be started is `Server`.
pub async fn process_picture(cfg: &Config, original: &Path, work: &Path) -> Result<ProcessedPicture, ProcessError> {
    let source = probe(cfg, original).await?;
    if !source.has_video || source.width == 0 || source.height == 0 {
        return Err(ProcessError::Unreadable("the result is not a picture".to_string()));
    }
    let (picture, poster) = (work.join("picture.webp"), work.join("poster.webp"));
    let (shown, small) = (picture_size(source.width, source.height), poster_size(source.width, source.height));
    webp_of(cfg, original, shown, "85", &picture).await?;
    webp_of(cfg, original, small, "78", &poster).await?;
    let at_poster = poster.clone();
    let thumbhash = tokio::task::spawn_blocking(move || takes_media::thumbhash_of(&at_poster))
        .await
        .map_err(|e| ProcessError::Server(format!("the ThumbHash could not be made: {e}")))?
        .map_err(ProcessError::Unreadable)?;
    Ok(ProcessedPicture { width: source.width, height: source.height, picture, picture_size: shown, poster, poster_size: small, thumbhash })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One MP4 box: a 32-bit size, the type, then `body` zero bytes.
    fn mp4_box(kind: &[u8; 4], body: usize) -> Vec<u8> {
        let mut b = ((8 + body) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend(std::iter::repeat_n(0u8, body));
        b
    }

    #[test]
    fn faststart_means_the_index_comes_first() {
        let ftyp = mp4_box(b"ftyp", 16);
        let (moov, mdat) = (mp4_box(b"moov", 40), mp4_box(b"mdat", 100));
        assert!(faststart(&[ftyp.clone(), moov.clone(), mdat.clone()].concat()));
        assert!(!faststart(&[ftyp.clone(), mdat.clone(), moov.clone()].concat()));
        assert!(!faststart(&[ftyp.clone(), moov.clone()].concat()), "no mdat at all");
        assert!(!faststart(&[ftyp.clone(), mdat.clone()].concat()), "no moov at all");
        assert!(!faststart(b""));
        assert!(!faststart(b"<html>error</html>"));
        // a 64-bit box size before the moov
        let mut big = 1u32.to_be_bytes().to_vec();
        big.extend_from_slice(b"free");
        big.extend_from_slice(&24u64.to_be_bytes());
        big.extend(std::iter::repeat_n(0u8, 8));
        assert!(faststart(&[ftyp.clone(), big, moov.clone(), mdat.clone()].concat()));
        // a last box whose size 0 means "to the end of the file"
        let mut to_end = 0u32.to_be_bytes().to_vec();
        to_end.extend_from_slice(b"mdat");
        to_end.extend(std::iter::repeat_n(0u8, 30));
        assert!(faststart(&[ftyp.clone(), moov.clone(), to_end.clone()].concat()));
        assert!(!faststart(&[ftyp.clone(), to_end, moov.clone()].concat()));
        // a box claiming more than the file holds ends the walk before the boxes after it
        let mut huge = u32::MAX.to_be_bytes().to_vec();
        huge.extend_from_slice(b"free");
        assert!(!faststart(&[ftyp, huge, moov, mdat].concat()));
    }

    #[test]
    fn the_preview_has_a_360_short_side_and_the_poster_a_480_long_side() {
        assert_eq!(preview_size(720, 1280), (360, 640));
        assert_eq!(preview_size(1280, 720), (640, 360));
        assert_eq!(preview_size(1680, 720), (840, 360));
        assert_eq!(preview_size(960, 960), (360, 360));
        assert_eq!(preview_size(720, 960), (360, 480));
        assert_eq!(preview_size(1000, 333), (1082, 360), "1081.08 rounds to the even 1082");
        assert_eq!(poster_size(1280, 720), (480, 270));
        assert_eq!(poster_size(720, 1280), (270, 480));
        assert_eq!(poster_size(1680, 720), (480, 206), "205.7 rounds to the even 206");
        assert_eq!(poster_size(960, 960), (480, 480));
        // never a zero or odd side
        assert_eq!(poster_size(10_000, 1), (480, 2));
        assert_eq!(preview_size(0, 0), (360, 360));
    }

    #[tokio::test]
    async fn no_more_than_two_tools_run_at_once() {
        // both slots taken: a third run waits and does not even start
        let held = TOOL_SLOTS.acquire_many(TOOL_JOBS as u32).await.unwrap();
        let waiting = tokio::spawn(run_tool("ffprobe", ["-version"], TOOL_LIMIT));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!waiting.is_finished(), "a tool ran while every slot was taken");
        drop(held);
        let out = tokio::time::timeout(Duration::from_secs(20), waiting).await.expect("it runs once a slot is free").unwrap();
        assert!(out.expect("ffprobe -version").starts_with(b"ffprobe"));
    }

    #[test]
    fn the_probe_reads_the_first_video_stream_and_the_format_length() {
        let json = br#"{"streams":[{"codec_type":"audio"},{"codec_type":"video","width":720,"height":1280}],"format":{"duration":"5.040000"}}"#;
        assert_eq!(
            parse_probe(json).unwrap(),
            Probe { width: 720, height: 1280, duration_ms: 5040, has_audio: true, has_video: true }
        );
        let audio_only = br#"{"streams":[{"codec_type":"audio"}],"format":{"duration":"1.0"}}"#;
        assert_eq!(parse_probe(audio_only).unwrap(), Probe { width: 0, height: 0, duration_ms: 1000, has_audio: true, has_video: false });
        assert_eq!(parse_probe(b"{}").unwrap(), Probe { width: 0, height: 0, duration_ms: 0, has_audio: false, has_video: false });
        assert!(parse_probe(b"not json").is_err());
    }

    #[test]
    fn only_known_extensions_get_a_demuxer() {
        assert_eq!(demuxer_for("png"), Some("image2"));
        assert_eq!(demuxer_for("m3u8"), None);
        assert_eq!(demuxer_for("txt"), None);
        assert_eq!(demuxer_for(""), None);
    }
}

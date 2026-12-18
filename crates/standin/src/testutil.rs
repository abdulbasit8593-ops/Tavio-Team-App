//! The one shared test helper: starts the stand-in on free ports with one tiny mp4, and makes tiny PNG / MP4 files.
//! The server's test harness re-exports `png` and `tiny_mp4` from here.

use std::path::{Path, PathBuf};

use crate::{serve, Options, Standin};

/// The key `start` uses (a test value).
pub const KEY: &str = "standin-key";

/// PNG bytes of a `w` x `h` image with some content.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode a PNG");
    out
}

/// A small H.264 MP4 of `seconds` seconds, `w` x `h`, 30 fps, a keyframe every second, index first (`+faststart`),
/// with a sine tone when `audio`. Written into `dir`; returns its path.
pub async fn tiny_mp4(dir: &Path, seconds: u32, w: u32, h: u32, audio: bool) -> PathBuf {
    let out = dir.join(format!("tiny-{w}x{h}-{seconds}s-{}.mp4", if audio { "audio" } else { "silent" }));
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-v", "error", "-f", "lavfi", "-i"]).arg(format!("testsrc2=size={w}x{h}:rate=30:duration={seconds}"));
    if audio {
        cmd.args(["-f", "lavfi", "-i"]).arg(format!("sine=frequency=440:duration={seconds}")).args(["-c:a", "aac"]);
    }
    cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "30", "-movflags", "+faststart", "-y"]).arg(&out);
    let status = cmd.status().await.expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg made the test video");
    out
}

/// A running stand-in (key `standin-key`, free ports on 127.0.0.1) whose only sample is one tiny 9:16 mp4 made in
/// `dir`. Returns the stand-in, the temp folder (keep it alive) and the sample's path.
pub async fn start(job_ms: u64) -> (Standin, tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new().prefix("standin ").tempdir().expect("a temp folder");
    let mp4 = tiny_mp4(dir.path(), 1, 180, 320, false).await;
    let s = serve(Options {
        api: "127.0.0.1:0".parse().unwrap(),
        files: "127.0.0.1:0".parse().unwrap(),
        samples: vec![mp4.clone()],
        job_ms,
        key: KEY.to_string(),
    })
    .await
    .expect("the stand-in starts");
    (s, dir, mp4)
}

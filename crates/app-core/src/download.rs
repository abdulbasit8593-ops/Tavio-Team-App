//! Download: a finished video or picture into the downloads folder, named by project and time. One on the team server
//! comes as its original through the server (a picture as the provider made it: a PNG, JPEG or WebP); a video made on
//! this computer only is its local proxy.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use takes_core::manifest::is_picture_size;
use takes_core::types::{picture_type_of, Hash128, MediaKind, Status};

use crate::core::Core;
use crate::remote::Remote;

const NOT_FINISHED: &str = "Only finished videos can be downloaded.";
const PICTURE_NOT_FINISHED: &str = "Only finished pictures can be downloaded.";
const NOT_HERE: &str = "This video is not on this computer yet.";
const NO_VIDEO: &str = "That video does not exist.";
const NOT_DOWNLOADED: &str = "This video is not downloaded yet.";
const FILE_GONE: &str = "The downloaded file is not there any more. Download it again.";
/// An item this laptop made: its file is the only copy, so there is nothing to download again.
pub const OWN_FILE_GONE: &str = "This file was moved or deleted. It is no longer in the project's folder on this computer.";
const ON_OTHER_LAPTOP: &str = "The file is on another laptop of yours.";

/// Where the full file of another person's item is, as a sentence.
pub fn on_laptop_of(name: Option<&str>) -> String {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => format!("The file is on {name}'s laptop."),
        None => "The file is on the laptop of the person who made it.".to_string(),
    }
}
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MAX_FOLDER_CHARS: usize = 80;
/// The longest server short id a file name takes (the server's are `g` and a few base-36 digits).
const MAX_SHORT_ID: usize = 32;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
    "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A project name as a Windows folder name: forbidden characters become `_`, trailing dots and spaces go, a reserved
/// device name gets `_` after its name part (`nul.txt` -> `nul_.txt`), at most 80 characters.
pub fn safe_folder_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(MAX_FOLDER_CHARS)
        .collect();
    let cut = replaced.trim_end_matches(['.', ' ']);
    let (stem, rest) = cut.split_at(cut.find('.').unwrap_or(cut.len()));
    let named = if !cut.is_empty() && RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem.trim_end())) {
        format!("{stem}_{rest}")
    } else {
        cut.to_string()
    };
    // The cap applies after the reserved-name fix, which adds a character.
    let capped: String = named.chars().take(MAX_FOLDER_CHARS).collect();
    let capped = capped.trim_end_matches(['.', ' ']);
    if capped.is_empty() { "Project".into() } else { capped.to_string() }
}

/// The id in a download's name: the server's short id (the one the video's Drive archive files carry) when it has one
/// made only of ASCII letters, digits, `-` and `_` (at most 32), else the local id.
pub(crate) fn name_id(short_id: Option<&str>, id: i64) -> String {
    match short_id {
        Some(s) if !s.is_empty() && s.len() <= MAX_SHORT_ID && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => {
            s.to_string()
        }
        _ => id.to_string(),
    }
}

impl Core {
    /// Saves the video as `<downloads>/<app name>/<project>/<YYYY-MM-DD>_<HHMM>_<id>.mp4` (the video's creation time in
    /// the given UTC offset; `<id>` is the server's short id when the video has one, else the local id), marks it
    /// downloaded and returns the path. A video with a server id is fetched from the server (its original), with its
    /// last frame beside it as `<name>_last.jpg` when it was asked for; one without copies the local proxy. A picture
    /// is saved the same way under its own type (`.png`, `.jpg` or `.webp`, read from the file's first bytes).
    pub fn download(&self, id: i64, utc_offset_min: i32) -> Result<String, String> {
        let (row, server_id, short_id) = self
            .db
            .read(|db| {
                let Some(row) = db.rows(&[id])?.into_iter().next() else { return Ok(None) };
                let (server_id, short_id): (Option<String>, Option<String>) = db
                    .conn()
                    .prepare_cached("SELECT server_id, short_id FROM generations WHERE id = ?1")?
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(Some((row, server_id, short_id)))
            })
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NO_VIDEO.to_string())?;
        // a picture is told by its size (1K to 4K); the sentences of a failed download name the right thing
        let picture = is_picture_size(row.resolution);
        if row.status != Status::Done as u8 {
            return Err(if picture { PICTURE_NOT_FINISHED } else { NOT_FINISHED }.into());
        }
        // made on a laptop (docs/v2/LAPTOP.md): the full file is in its maker's project folder and nowhere else. An
        // item this laptop made is already saved; one of another laptop cannot be fetched.
        if row.file_where.as_deref() == Some("laptop") {
            return match (row.mine, row.downloaded, row.download_path) {
                (true, true, Some(path)) if std::path::Path::new(&path).is_file() => Ok(path),
                (true, true, Some(_)) => Err(OWN_FILE_GONE.into()),
                (true, ..) => Err(ON_OTHER_LAPTOP.into()),
                (false, ..) => Err(on_laptop_of(row.made_by_name.as_deref())),
            };
        }
        let wants_last_frame: bool = self
            .db
            .read(|db| {
                let params: String =
                    db.conn().prepare_cached("SELECT params FROM generations WHERE id = ?1")?.query_row([id], |r| r.get(0))?;
                Ok(serde_json::from_str::<serde_json::Value>(&params).ok().and_then(|v| v.get("return_last_frame").and_then(|b| b.as_bool())).unwrap_or(false))
            })
            .unwrap_or(false);
        let source = match (&self.remote, server_id) {
            (Some(remote), Some(server_id)) => Source::Server(remote.clone(), server_id),
            _ => {
                let proxy = row.proxy.as_deref().and_then(Hash128::from_hex).ok_or_else(|| NOT_FINISHED.to_string())?;
                let path = self.store.path(MediaKind::Proxy, proxy);
                if !path.is_file() {
                    return Err(NOT_HERE.into());
                }
                Source::Proxy(path)
            }
        };
        let project = self
            .db
            .read(|db| db.project_card(row.project_id))
            .map_err(|e| e.to_string())?
            .map_or_else(|| "Project".to_string(), |p| p.name);
        let offset = utc_offset_min
            .checked_mul(60)
            .and_then(FixedOffset::east_opt)
            .ok_or_else(|| "That time zone is not valid.".to_string())?;
        let at = DateTime::from_timestamp(row.created_at, 0)
            .ok_or_else(|| "That time is not valid.".to_string())?
            .with_timezone(&offset);
        let file = format!(
            "{:04}-{:02}-{:02}_{:02}{:02}_{}.mp4",
            at.year(),
            at.month(),
            at.day(),
            at.hour(),
            at.minute(),
            name_id(short_id.as_deref(), id)
        );
        let dir = self.downloads.join(safe_folder_name(&self.app_name)).join(safe_folder_name(&project));
        let mut dest = dir.join(file);
        match source {
            Source::Proxy(path) => copy_over(&path, &dest).map_err(saved_error)?,
            Source::Server(remote, server_id) => {
                dest = fetch_over(remote.as_ref(), &server_id, &dest)
                    .map_err(|e| if picture { e.replacen(VIDEO_NOT_SAVED, PICTURE_NOT_SAVED, 1) } else { e })?;
                if wants_last_frame {
                    // best effort: a missing or failed last frame never fails the download
                    let _ = fetch_last_frame(remote.as_ref(), &server_id, &dest);
                }
            }
        }
        let path = dest.display().to_string();
        self.db.write(|db| db.set_downloaded(id, &path)).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Saves a clip of the team's library as `<downloads>/<app name>/Library/<name>_<short id>.mp4` (a picture under its
    /// own type) and returns the path. `server_id` is the server's id of the clip's take; the file is its original,
    /// fetched from the server, which hands a library clip to everyone on the team. `name` is the clip's own name (when
    /// it has none the file is `clip_<short id>`), `short_id` the take's short id.
    pub fn download_library(&self, server_id: &str, short_id: &str, name: &str, picture: bool) -> Result<String, String> {
        let remote = self.remote.as_ref().ok_or_else(|| "The library is on the team server. Sign in first.".to_string())?;
        let stem = if name.trim().is_empty() { "clip".to_string() } else { safe_folder_name(name.trim()) };
        let file = format!("{stem}_{}.mp4", name_id(Some(short_id), 0));
        let dest = self.downloads.join(safe_folder_name(&self.app_name)).join("Library").join(file);
        let saved = fetch_over(remote.as_ref(), server_id, &dest)
            .map_err(|e| if picture { e.replacen(VIDEO_NOT_SAVED, PICTURE_NOT_SAVED, 1) } else { e })?;
        Ok(saved.display().to_string())
    }

    /// The file the video's last download wrote, for Show in folder: absolute, with the system's separators. A video
    /// never downloaded, or whose file was moved or deleted since, is a sentence for the editor.
    pub fn downloaded_file(&self, id: i64) -> Result<PathBuf, String> {
        let row = self
            .db
            .read(|db| Ok(db.rows(&[id])?.into_iter().next()))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NO_VIDEO.to_string())?;
        let path = match (row.downloaded, row.download_path) {
            (true, Some(p)) if !p.is_empty() => PathBuf::from(p),
            _ => return Err(NOT_DOWNLOADED.into()),
        };
        let path = std::path::absolute(&path).unwrap_or(path);
        if !path.is_file() {
            return Err(if row.file_where.as_deref() == Some("laptop") { OWN_FILE_GONE } else { FILE_GONE }.into());
        }
        Ok(path)
    }
}

/// The command that opens Windows Explorer at a file's folder with the file selected: `explorer.exe /select, "<file>"`.
/// The path is its own argument, always quoted (Explorer splits an unquoted one at a comma); no shell runs it. Explorer
/// answers 1 even when it worked, so its exit code means nothing.
#[cfg(windows)]
pub fn reveal_command(file: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(file.as_os_str());
    quoted.push("\"");
    let mut c = std::process::Command::new("explorer.exe");
    c.arg("/select,").raw_arg(quoted);
    c
}

/// Elsewhere (development only): the system's file manager at the file (macOS) or at its folder.
#[cfg(not(windows))]
pub fn reveal_command(file: &Path) -> std::process::Command {
    if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(file);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(file.parent().unwrap_or(file));
        c
    }
}

/// Where a download comes from.
enum Source {
    Proxy(PathBuf),
    /// The team server and the video's id there.
    Server(Arc<dyn Remote>, String),
}

const VIDEO_NOT_SAVED: &str = "The video could not be saved";
const PICTURE_NOT_SAVED: &str = "The picture could not be saved";

fn saved_error(e: std::io::Error) -> String {
    format!("{VIDEO_NOT_SAVED}: {e}")
}

/// A temporary name beside the destination, unique per call: downloads run on several threads and may share a folder.
fn temp_beside(dest: &Path) -> std::io::Result<PathBuf> {
    let dir = dest.parent().expect("a destination has a folder");
    std::fs::create_dir_all(dir)?;
    Ok(dir.join(format!(".tmp-{}-{}", std::process::id(), TMP_COUNTER.fetch_add(1, Ordering::Relaxed))))
}

/// The original from the server into a temporary file beside the destination, then renamed over it; nothing is left
/// behind when it fails. A file that is a picture by its first bytes gets that type's extension in place of `.mp4`.
/// Returns where it was saved.
fn fetch_over(remote: &dyn Remote, server_id: &str, dest: &Path) -> Result<PathBuf, String> {
    let tmp = temp_beside(dest).map_err(saved_error)?;
    let done = remote.original(server_id, &tmp).map_err(|e| e.sentence()).and_then(|()| {
        let dest = match picture_type_of(&tmp) {
            Some((ext, _)) => dest.with_extension(ext),
            None => dest.to_path_buf(),
        };
        std::fs::rename(&tmp, &dest).map_err(saved_error).map(|()| dest)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// The last frame as `<name>_last.jpg` beside the video, through a temporary file like the video itself.
fn fetch_last_frame(remote: &dyn Remote, server_id: &str, video: &Path) -> Result<(), String> {
    let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dest = video.with_file_name(format!("{stem}_last.jpg"));
    let tmp = temp_beside(&dest).map_err(saved_error)?;
    let done = match remote.last_frame(server_id, &tmp) {
        Ok(true) => std::fs::rename(&tmp, &dest).map_err(saved_error),
        Ok(false) => Err(String::new()),
        Err(e) => Err(e.sentence()),
    };
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Written beside the destination, then renamed over it, so a reader never sees half a file.
fn copy_over(source: &Path, dest: &Path) -> std::io::Result<()> {
    let tmp = temp_beside(dest)?;
    let done = std::fs::copy(source, &tmp).and_then(|_| std::fs::rename(&tmp, dest));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

//! Files out. Making happens in the app on the person's laptop, so the full file of a finished item is already on
//! this computer, in its project's folder (or on another laptop, when another person or another of the person's
//! laptops made it). A pull asks the running app where each file is (`door.rs`) and copies the ones that are here
//! into a folder, with an index (`takes-pull.tsv`) so a second pull skips what it already has and never overwrites
//! another video. The files in the project's folder are only read. Reference files go the other way through the
//! app's door too (`takes ref add`, `refs_add`): the app keeps them, and nothing is uploaded from here.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::door::{AppDoor, DoorError};

/// Files moved at once.
pub const PARALLEL: usize = 4;
/// The most items the app is asked about in one call.
const ASK: usize = 500;

/// Runs `job` on every index below `n`, `PARALLEL` at a time, and returns the results in order.
pub fn parallel<T: Send>(n: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..PARALLEL.min(n.max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                let r = job(i);
                results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r);
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().map(|r| r.expect("every index ran")).collect()
}

/// A file name made safe on Windows and elsewhere: no path characters, no control characters, at most 80 characters.
pub fn safe_name(raw: &str) -> String {
    let cleaned: String =
        raw.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(80).collect::<String>().trim().trim_end_matches('.').to_string();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
        "LPT7", "LPT8", "LPT9",
    ];
    if cleaned.is_empty() {
        return "video".to_string();
    }
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&cleaned)) {
        return format!("{cleaned}_");
    }
    cleaned
}

pub const PULL_INDEX: &str = "takes-pull.tsv";

/// An item whose own file is on this laptop.
#[derive(Clone, Debug)]
pub struct Here {
    pub id: String,
    pub short: String,
    pub key: String,
    /// The item's own file, in its project's folder. It is only ever read.
    pub file: PathBuf,
}

/// What a pull did.
#[derive(Debug, Default)]
pub struct Pulled {
    /// The copies made in the folder asked for.
    pub saved: Vec<PathBuf>,
    pub already: usize,
    pub failed: Vec<String>,
    /// Every item whose own file is on this laptop (copied or not).
    pub here: Vec<Here>,
    /// The items no file can be given of, each with the sentence that says why: where its file is (another person's
    /// laptop, another laptop of the person), that it was moved or deleted, or that it failed: (short id, sentence).
    pub elsewhere: Vec<(String, String)>,
    /// The items that are still being made (their short ids, or the id as it was asked).
    pub not_ready: Vec<String>,
}

/// file name -> generation id, from the folder's index.
fn read_index(dir: &Path) -> HashMap<String, String> {
    let Ok(f) = File::open(dir.join(PULL_INDEX)) else { return HashMap::new() };
    BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let file = parts.next()?.to_string();
            let _short = parts.next()?;
            let _key = parts.next()?;
            let id = parts.next()?.trim().to_string();
            (file != "file").then_some((file, id))
        })
        .collect()
}

/// A sentence of this program's own, as the kind of error a pull answers.
fn local(message: String) -> DoorError {
    DoorError::App { code: "refused".to_string(), message }
}

/// Copies `from` to `to` through `<to>.part`, so `to` is either whole or absent. The source is only read.
fn copy_whole(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Asks the running app where the own file of each row (`id`, `short`, `key`; `id` may be a short id as the person
/// typed it) is on this laptop. With `dir`, each file that is here is copied into it as `<key>.mp4` (`<short>.mp4`
/// without a key; `<key>_<short>.mp4` when that name holds another video; a picture under its own type), and the
/// folder's index is kept. Without `dir` nothing is copied: `here` says where each file is. An item whose file is
/// not on this laptop is answered with the app's own sentence that says where it is.
pub fn pull(door: &AppDoor, rows: &[Value], dir: Option<&Path>) -> Result<Pulled, DoorError> {
    let text = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let mut out = Pulled::default();
    // 1. where each file is, as the app says it
    for part in rows.chunks(ASK) {
        let ids: Vec<Value> = part.iter().map(|row| json!(text(row, "id"))).collect();
        let answer = door.call("files", json!({"ids": ids}))?;
        let items = answer["items"].as_array().cloned().unwrap_or_default();
        for (row, item) in part.iter().zip(items.iter().chain(std::iter::repeat(&Value::Null))) {
            let asked = text(row, "id");
            let short = Some(text(row, "short")).filter(|s| !s.is_empty()).or_else(|| item["short"].as_str().map(str::to_string)).unwrap_or_else(|| asked.clone());
            let id = item["id"].as_str().map_or(asked, str::to_string);
            match (item["file"].as_str(), item["state"].as_str()) {
                (Some(file), _) => out.here.push(Here { id, short, key: text(row, "key"), file: PathBuf::from(file) }),
                // one that ended without a result never has a file
                (None, Some("failed")) => out.elsewhere.push((short, "It failed, so there is no file.".to_string())),
                (None, Some("cancelled")) => out.elsewhere.push((short, "It was cancelled, so there is no file.".to_string())),
                (None, Some(state)) if state != "done" => out.not_ready.push(short),
                (None, _) => out.elsewhere.push((short, item["problem"].as_str().unwrap_or("The app did not say where this file is.").to_string())),
            }
        }
    }
    let Some(dir) = dir else { return Ok(out) };
    // 2. the copies: every file name is decided first (one thread), then the files are copied in parallel
    std::fs::create_dir_all(dir).map_err(|e| local(format!("Cannot make the folder {}: {e}", dir.display())))?;
    let mut index = read_index(dir);
    let mut jobs: Vec<(String, &Here)> = Vec::new();
    for item in &out.here {
        if let Some((file, _)) = index.iter().find(|(_, gid)| **gid == item.id) {
            if dir.join(file).is_file() {
                out.already += 1;
                continue;
            }
        }
        let base = if item.key.is_empty() { safe_name(&item.short) } else { safe_name(&item.key) };
        let ext = match item.file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
            Some(picture @ ("png" | "jpg" | "webp")) => picture.to_string(),
            _ => "mp4".to_string(),
        };
        let mut file = format!("{base}.{ext}");
        let taken = |f: &str, index: &HashMap<String, String>| index.get(f).is_some_and(|g| *g != item.id) || (dir.join(f).exists() && !index.contains_key(f));
        if taken(&file, &index) || jobs.iter().any(|j| j.0 == file) {
            file = format!("{base}_{}.{ext}", safe_name(&item.short));
        }
        index.insert(file.clone(), item.id.clone());
        jobs.push((file, item));
    }
    let results = parallel(jobs.len(), |i| {
        let (file, item) = &jobs[i];
        copy_whole(&item.file, &dir.join(file)).map_err(|e| format!("{}: the file could not be copied ({e}).", item.short))
    });
    let mut lines = Vec::new();
    for ((file, item), result) in jobs.iter().zip(results) {
        match result {
            Ok(()) => {
                out.saved.push(dir.join(file));
                lines.push(format!("{file}\t{}\t{}\t{}\n", item.short, crate::fmt::one_line(&item.key), item.id));
            }
            Err(e) => out.failed.push(e),
        }
    }
    if !lines.is_empty() {
        let path = dir.join(PULL_INDEX);
        let new_file = !path.exists();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| local(format!("Cannot write {}: {e}", path.display())))?;
        let mut text = String::new();
        if new_file {
            text.push_str("file\tshort\tkey\tid\n");
        }
        text.extend(lines);
        f.write_all(text.as_bytes()).map_err(|e| local(format!("Cannot write {}: {e}", path.display())))?;
    }
    Ok(out)
}

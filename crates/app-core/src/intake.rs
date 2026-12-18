//! Reference files: checked, copied into the media store exactly as they are, and recorded. A file is in as soon as
//! that is done (`ref_take_path`, `ref_take_bytes`): no picture is decoded for it, only its first bytes are read for
//! its size. A picture's small WebP picture is made afterwards (`ref_thumb`), so the Make form shows the file at once.
//! `ref_add_path` and `ref_add_bytes` do both in one call, for the person's agent.

use std::path::Path;
use std::sync::{Condvar, Mutex};

use image::ImageFormat;
use serde::Serialize;
use takes_client_db::{NewRefFile, RefFile};
use takes_core::types::{ref_ext, Hash128, MediaKind, RefKind};
use takes_media::{picture_size, picture_size_of, small_picture, small_picture_of, PictureError};

use crate::core::Core;

pub const MAX_REF_BYTES: u64 = 200 * 1024 * 1024;
pub const THUMB_SIDE: u32 = 384;
const MAX_THUMB_BYTES: usize = 512 * 1024;

const NOT_OPENED: &str = "That file could not be opened.";
const NOT_SUPPORTED: &str =
    "That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio.";
const EMPTY: &str = "That file is empty.";
const TOO_LARGE: &str = "That file is too large. The limit is 200 MB.";
const BAD_IMAGE: &str = "That image could not be read. Save it again as PNG or JPG and retry.";
const BAD_THUMB: &str = "That thumbnail could not be used.";
const NOT_IN_LIBRARY: &str = "That file is not in the library.";

/// One answer per file of a drop: the library entry, or the sentence that says why not.
#[derive(Serialize)]
pub struct RefResult {
    pub name: String,
    pub file: Option<RefFile>,
    pub error: Option<String>,
}

/// The lower-cased extension of `name` when `ref_ext` knows it.
fn known_ext(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    ref_ext(&ext).map(|_| ext)
}

/// The extension a pasted image gets when its name has none we know.
fn guessed_ext(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

fn check_size(len: u64) -> Result<(), String> {
    if len == 0 {
        return Err(EMPTY.into());
    }
    if len > MAX_REF_BYTES {
        return Err(TOO_LARGE.into());
    }
    Ok(())
}

/// What the picture code's answer means to the person: the file cannot be opened, or it is no picture the app reads.
fn picture_trouble(e: PictureError) -> String {
    match e {
        PictureError::Open => NOT_OPENED.to_string(),
        PictureError::Read => BAD_IMAGE.to_string(),
    }
}

/// How many pictures are decoded at once. A large picture takes some hundred megabytes while it is decoded, so thirty
/// pictures added in one go are not all decoded at the same moment.
fn decode_places() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 6)
}

static DECODING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// One of the `decode_places`: taken while a picture is decoded, given back when it is dropped.
struct DecodePlace;

impl DecodePlace {
    fn take() -> DecodePlace {
        let (count, freed) = &DECODING;
        let mut busy = count.lock().unwrap_or_else(|e| e.into_inner());
        while *busy >= decode_places() {
            busy = freed.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy += 1;
        DecodePlace
    }
}

impl Drop for DecodePlace {
    fn drop(&mut self) {
        let (count, freed) = &DECODING;
        let mut busy = count.lock().unwrap_or_else(|e| e.into_inner());
        *busy = busy.saturating_sub(1);
        freed.notify_one();
    }
}

fn is_webp(b: &[u8]) -> bool {
    b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP"
}

/// Decodes `%XX` sequences as UTF-8 (the name header of `ref_add_bytes`); anything malformed stays as it is.
pub fn percent_decode(v: &str) -> String {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(n) = hex {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What is known of a file once it is in the store.
struct Taken<'a> {
    name: &'a str,
    ext: &'a str,
    kind: RefKind,
    hash: Hash128,
    bytes: u64,
    width: u32,
    height: u32,
    thumb: Option<Hash128>,
}

impl Core {
    /// Takes the file at `path` in, as it is: checked (it is a file, of a type the app takes, not empty, not too
    /// large, and a picture's first bytes say what size it is), copied into the store and recorded. Nothing is
    /// decoded, so this is fast also for a large picture; its small picture is made afterwards (`ref_thumb`). Its
    /// extension decides the kind and its file name is kept as the name.
    pub fn ref_take_path(&self, path: &Path, now: i64) -> Result<RefFile, String> {
        let meta = std::fs::metadata(path).map_err(|_| NOT_OPENED.to_string())?;
        if !meta.is_file() {
            return Err(NOT_OPENED.into());
        }
        let name = file_name(path);
        let ext = known_ext(&name).ok_or_else(|| NOT_SUPPORTED.to_string())?;
        let (kind, _) = ref_ext(&ext).ok_or_else(|| NOT_SUPPORTED.to_string())?;
        check_size(meta.len())?; // from the metadata: a huge file is never read
        let (width, height) = if kind == RefKind::Image { picture_size(path).map_err(picture_trouble)? } else { (0, 0) };
        let (hash, bytes) = self.store.put_ref_file(path, &ext).map_err(|_| NOT_OPENED.to_string())?;
        check_size(bytes)?; // what was really copied (the file may have changed since it was looked at)
        self.record(Taken { name: &name, ext: &ext, kind, hash, bytes, width, height, thumb: None }, now)
    }

    /// `ref_take_path` for pasted or dropped bytes. A name without a known extension is typed by the bytes (png,
    /// jpeg, webp).
    pub fn ref_take_bytes(&self, name: &str, bytes: &[u8], now: i64) -> Result<RefFile, String> {
        let ext = match known_ext(name) {
            Some(e) => e,
            None => guessed_ext(bytes).ok_or_else(|| NOT_SUPPORTED.to_string())?.to_string(),
        };
        let (kind, _) = ref_ext(&ext).ok_or_else(|| NOT_SUPPORTED.to_string())?;
        check_size(bytes.len() as u64)?;
        let (width, height) = if kind == RefKind::Image { picture_size_of(bytes).map_err(picture_trouble)? } else { (0, 0) };
        let hash = self.store.put_ref_bytes(bytes, &ext).map_err(|_| NOT_OPENED.to_string())?;
        self.record(Taken { name, ext: &ext, kind, hash, bytes: bytes.len() as u64, width, height, thumb: None }, now)
    }

    /// Makes the small picture of a picture reference that has none yet, from the stored file, and returns the file
    /// as it is then. A file that has one is answered as it is, and so is a video or a sound file (the web view reads
    /// those: `ref_set_probe`). `Err` with the sentence when the picture cannot be read. At most `decode_places`
    /// pictures are decoded at once; the others wait for their turn.
    pub fn ref_thumb(&self, id: i64) -> Result<RefFile, String> {
        let file = self.ref_one(id)?;
        if file.kind != RefKind::Image.as_str() || file.thumb.is_some() {
            return Ok(file);
        }
        let hash = Hash128::from_hex(&file.hash).ok_or_else(|| NOT_IN_LIBRARY.to_string())?;
        let _place = DecodePlace::take();
        // another call may have made it while this one waited for its turn
        let file = self.ref_one(id)?;
        if file.thumb.is_some() {
            return Ok(file);
        }
        let small = small_picture(&self.store.ref_path(hash, &file.ext), THUMB_SIDE).map_err(picture_trouble)?;
        let thumb = self.store.put_bytes(MediaKind::Poster, &small.webp).map_err(|_| NOT_OPENED.to_string())?;
        self.db.write(|db| db.set_ref_probe(id, small.width, small.height, file.duration_ms, Some(thumb))).map_err(|e| e.to_string())?;
        self.ref_one(id)
    }

    /// `ref_thumb` by the file's content hash: for the code that tells the team server of a reference and needs its
    /// small picture then (`drain.rs`). True when the reference has a small picture afterwards.
    pub(crate) fn ref_thumb_of(&self, hash: Hash128) -> bool {
        let id = self.db.read(|db| Ok(db.conn().prepare_cached("SELECT id FROM ref_files WHERE hash = ?1")?.query_row([hash.0.as_slice()], |r| r.get::<_, i64>(0))?));
        id.ok().and_then(|id| self.ref_thumb(id).ok()).is_some_and(|f| f.thumb.is_some())
    }

    /// Adds the file at `path` with its small picture, in one call; its extension decides the kind and its file name
    /// is kept as the name. A picture that cannot be read is not added at all.
    pub fn ref_add_path(&self, path: &Path, now: i64) -> Result<RefFile, String> {
        let meta = std::fs::metadata(path).map_err(|_| NOT_OPENED.to_string())?;
        if !meta.is_file() {
            return Err(NOT_OPENED.into());
        }
        let name = file_name(path);
        let ext = known_ext(&name).ok_or_else(|| NOT_SUPPORTED.to_string())?;
        check_size(meta.len())?; // from the metadata: a huge file is never read
        let bytes = std::fs::read(path).map_err(|_| NOT_OPENED.to_string())?;
        self.ref_add(&name, &ext, &bytes, now)
    }

    /// Adds pasted or dropped bytes with their small picture. A name without a known extension is typed by the bytes
    /// (png, jpeg, webp).
    pub fn ref_add_bytes(&self, name: &str, bytes: &[u8], now: i64) -> Result<RefFile, String> {
        let ext = match known_ext(name) {
            Some(e) => e,
            None => guessed_ext(bytes).ok_or_else(|| NOT_SUPPORTED.to_string())?.to_string(),
        };
        check_size(bytes.len() as u64)?;
        self.ref_add(name, &ext, bytes, now)
    }

    /// One result per path, in order; a bad file never stops the others.
    pub fn ref_add_paths(&self, paths: &[String], now: i64) -> Vec<RefResult> {
        paths
            .iter()
            .map(|p| {
                let path = Path::new(p);
                let name = file_name(path);
                match self.ref_add_path(path, now) {
                    Ok(f) => RefResult { name, file: Some(f), error: None },
                    Err(e) => RefResult { name, file: None, error: Some(e) },
                }
            })
            .collect()
    }

    fn ref_add(&self, name: &str, ext: &str, bytes: &[u8], now: i64) -> Result<RefFile, String> {
        let (kind, _) = ref_ext(ext).ok_or_else(|| NOT_SUPPORTED.to_string())?;
        let (width, height, thumb) = if kind == RefKind::Image {
            let small = {
                let _place = DecodePlace::take();
                small_picture_of(bytes, THUMB_SIDE).map_err(picture_trouble)?
            };
            (small.width, small.height, Some(self.store.put_bytes(MediaKind::Poster, &small.webp).map_err(|_| NOT_OPENED.to_string())?))
        } else {
            (0, 0, None)
        };
        // the bytes go into the store as they are: not resized, not compressed again, not converted
        let hash = self.store.put_ref_bytes(bytes, ext).map_err(|_| NOT_OPENED.to_string())?;
        let file = self.record(Taken { name, ext, kind, hash, bytes: bytes.len() as u64, width, height, thumb }, now)?;
        // the same file was taken in before without its small picture (the Make form shows a file first): it has one now
        if file.thumb.is_none() && thumb.is_some() {
            self.db.write(|db| db.set_ref_probe(file.id, width, height, file.duration_ms, thumb)).map_err(|e| e.to_string())?;
            return self.ref_one(file.id);
        }
        Ok(file)
    }

    /// Records a file that is in the store. The same content taken in again is the entry it already has.
    fn record(&self, taken: Taken, now: i64) -> Result<RefFile, String> {
        let new = NewRefFile {
            hash: taken.hash,
            kind: taken.kind,
            ext: taken.ext.to_string(),
            name: taken.name.to_string(),
            bytes: taken.bytes,
            width: taken.width,
            height: taken.height,
            duration_ms: 0,
            thumb: taken.thumb,
            created_at: now,
        };
        let id = self.db.write(|db| db.upsert_ref_file(&new)).map_err(|e| e.to_string())?;
        self.ref_one(id)
    }

    fn ref_one(&self, id: i64) -> Result<RefFile, String> {
        self.ref_files(&[id])?.into_iter().next().ok_or_else(|| NOT_IN_LIBRARY.to_string())
    }

    /// Stores what the web view read from a video or audio file. A thumbnail must be a WebP of at most 512 KiB.
    pub fn ref_set_probe(&self, id: i64, width: u32, height: u32, duration_ms: u32, thumb_webp: Option<&[u8]>) -> Result<RefFile, String> {
        if let Some(t) = thumb_webp {
            if !is_webp(t) || t.len() > MAX_THUMB_BYTES {
                return Err(BAD_THUMB.into());
            }
        }
        self.ref_one(id)?;
        let thumb: Option<Hash128> = match thumb_webp {
            Some(t) => Some(self.store.put_bytes(MediaKind::Poster, t).map_err(|_| BAD_THUMB.to_string())?),
            None => None,
        };
        self.db.write(|db| db.set_ref_probe(id, width, height, duration_ms, thumb)).map_err(|e| e.to_string())?;
        self.ref_one(id)
    }

    pub fn ref_files(&self, ids: &[i64]) -> Result<Vec<RefFile>, String> {
        self.db.read(|db| db.ref_files(ids)).map_err(|e| e.to_string())
    }
}

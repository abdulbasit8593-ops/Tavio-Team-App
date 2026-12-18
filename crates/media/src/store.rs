//! Content-addressed file store: `<root>/<dir>/<first 2 hex>/<hex>.<ext>`. A missing file can be fetched on demand
//! (`set_fetcher`, `fill`: one fetch per file however many requests wait for it); every file that comes from elsewhere is
//! hash-checked before it lands (`put_verified`, `put_ref_verified`). Previews, proxies and pictures form a cache that
//! `evict` trims, least recently used first; posters and references are never evicted.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant, SystemTime};

use takes_core::types::{ref_ext, Hash128, MediaKind};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A file the store was asked for and does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    Media(MediaKind, Hash128),
    /// A reference file and its extension (one of `ref_ext`, lower case).
    Ref(Hash128, String),
    /// The compressed picture of the reference with this hash.
    RefPreview(Hash128),
}

/// Fetches a missing file into the store (through `put_verified` / `put_ref_verified`).
pub type Fetcher = Arc<dyn Fn(&Miss) -> io::Result<()> + Send + Sync>;

/// How long a request waits for a fetch another request started before it answers without the file.
pub const FILL_WAIT: Duration = Duration::from_secs(120);

/// A file served or written within this time counts as in use: serving touches an older preview or proxy (sets its
/// modification time to now), and `evict` never removes a younger file.
pub const IN_USE: Duration = Duration::from_secs(3600);

/// One fetch in progress; the requests waiting for it sleep on `cv`.
#[derive(Default)]
struct Flight {
    done: Mutex<bool>,
    cv: Condvar,
}

impl Flight {
    /// Until the fetch ends or `limit` has passed.
    fn wait(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            let now = Instant::now();
            if now >= deadline {
                return;
            }
            done = self.cv.wait_timeout(done, deadline - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

/// Ends a flight however the fetcher returns (a panic included): the waiters wake and the next miss fetches again.
struct Landing<'a> {
    store: &'a Store,
    path: &'a Path,
    flight: &'a Arc<Flight>,
}

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        {
            let mut flights = self.store.flights();
            if flights.get(self.path).is_some_and(|f| Arc::ptr_eq(f, self.flight)) {
                flights.remove(self.path);
            }
        }
        *self.flight.done.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.flight.cv.notify_all();
    }
}

pub struct Store {
    root: PathBuf,
    fetcher: RwLock<Option<Fetcher>>,
    /// Files being fetched, by their place in the store. Used only on a miss, never on a hit.
    flights: Mutex<HashMap<PathBuf, Arc<Flight>>>,
    fill_wait: Duration,
}

fn mismatch() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the content does not match its hash")
}

fn bad_ext() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "unknown reference extension")
}

/// The content hash of a file, read in pieces (references are up to 200 MB).
fn hash_file(path: &Path) -> io::Result<Hash128> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    Ok(Hash128(out))
}

/// True when a file modified at `modified` counts as in use at `now` (a time in the future does too).
fn in_use(now: SystemTime, modified: SystemTime) -> bool {
    now.duration_since(modified).map_or(true, |age| age < IN_USE)
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Store> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(Store { root, fetcher: RwLock::new(None), flights: Mutex::new(HashMap::new()), fill_wait: FILL_WAIT })
    }

    /// Another wait for fetches started by other requests (tests use a short one).
    pub fn with_fill_wait(mut self, wait: Duration) -> Store {
        self.fill_wait = wait;
        self
    }

    /// From now on a missing file is fetched with `f` before it is answered as missing.
    pub fn set_fetcher(&self, f: Fetcher) {
        *self.fetcher.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    fn flights(&self) -> MutexGuard<'_, HashMap<PathBuf, Arc<Flight>>> {
        self.flights.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn miss_path(&self, miss: &Miss) -> Option<PathBuf> {
        match miss {
            Miss::Media(kind, hash) => Some(self.path(*kind, *hash)),
            Miss::Ref(hash, ext) => ref_ext(ext).map(|_| self.ref_path(*hash, ext)),
            Miss::RefPreview(hash) => Some(self.ref_preview_path(*hash)),
        }
    }

    /// Fetches a missing file with the fetcher: one fetch per file however many requests ask at once; the others wait
    /// for it (at most the fill wait). True when the file is in the store afterwards; false without a fetcher.
    pub fn fill(&self, miss: &Miss) -> bool {
        let Some(fetcher) = self.fetcher.read().unwrap_or_else(|e| e.into_inner()).clone() else {
            return false;
        };
        let Some(path) = self.miss_path(miss) else { return false };
        if path.is_file() {
            return true;
        }
        let (flight, lead) = {
            let mut flights = self.flights();
            match flights.get(&path) {
                Some(f) => (f.clone(), false),
                None => {
                    let f = Arc::new(Flight::default());
                    flights.insert(path.clone(), f.clone());
                    (f, true)
                }
            }
        };
        if lead {
            let _landing = Landing { store: self, path: &path, flight: &flight };
            // a fetch that ended between the check above and taking the lead may have brought it already
            if !path.is_file() {
                let _ = fetcher(miss);
            }
        } else {
            flight.wait(self.fill_wait);
        }
        path.is_file()
    }

    fn is_filling(&self, path: &Path) -> bool {
        self.flights().contains_key(path)
    }

    /// Copies `src` into the store unless its content is already there; returns the content hash.
    pub fn put_file(&self, kind: MediaKind, src: &Path) -> io::Result<Hash128> {
        self.put_bytes(kind, &std::fs::read(src)?)
    }

    /// Stores `bytes` unless that content is already there; returns the content hash.
    pub fn put_bytes(&self, kind: MediaKind, bytes: &[u8]) -> io::Result<Hash128> {
        let hash = Hash128::of(bytes);
        write_once(&self.path(kind, hash), bytes)?;
        Ok(hash)
    }

    /// Stores `bytes` as the file of `expected`; `InvalidData` and nothing written when their hash differs.
    pub fn put_verified(&self, kind: MediaKind, expected: Hash128, bytes: &[u8]) -> io::Result<()> {
        if Hash128::of(bytes) != expected {
            return Err(mismatch());
        }
        write_once(&self.path(kind, expected), bytes)
    }

    /// Moves the finished temporary file `src` (same volume as the store) into the store as the file of `expected`;
    /// `InvalidData` when its hash differs, and then `src` is left for the caller to remove.
    pub fn put_file_verified(&self, kind: MediaKind, expected: Hash128, src: &Path) -> io::Result<()> {
        if hash_file(src)? != expected {
            return Err(mismatch());
        }
        adopt(src, &self.path(kind, expected))
    }

    /// `put_file_verified` for a reference file with extension `ext` (one of `ref_ext`, lower case).
    pub fn put_ref_verified(&self, expected: Hash128, ext: &str, src: &Path) -> io::Result<()> {
        if ref_ext(ext).is_none() {
            return Err(bad_ext());
        }
        if hash_file(src)? != expected {
            return Err(mismatch());
        }
        adopt(src, &self.ref_path(expected, ext))
    }

    /// Stores a reference file as `<root>/ref/<2 hex>/<hex>.<ext>`. `ext` must be one of `ref_ext`, lower case.
    pub fn put_ref_bytes(&self, bytes: &[u8], ext: &str) -> io::Result<Hash128> {
        if ref_ext(ext).is_none() {
            return Err(bad_ext());
        }
        let hash = Hash128::of(bytes);
        write_once(&self.ref_path(hash, ext), bytes)?;
        Ok(hash)
    }

    /// Copies the file at `src` into the store as a reference with extension `ext` (one of `ref_ext`, lower case),
    /// exactly as it is: it is read once, in pieces, hashed while it is copied, and never held whole in memory.
    /// Returns the content hash and the number of bytes. When the store already has that content, the copy is dropped.
    pub fn put_ref_file(&self, src: &Path, ext: &str) -> io::Result<(Hash128, u64)> {
        if ref_ext(ext).is_none() {
            return Err(bad_ext());
        }
        let dir = self.root.join("ref");
        std::fs::create_dir_all(&dir)?;
        // beside the references, so the finished copy is moved into its place without another copy
        let tmp = dir.join(format!(".tmp-{}-{}", std::process::id(), TMP_COUNTER.fetch_add(1, Ordering::Relaxed)));
        let copied = (|| {
            let mut from = std::fs::File::open(src)?;
            let mut to = std::fs::File::create(&tmp)?;
            let mut hasher = blake3::Hasher::new();
            let mut buf = vec![0u8; 1024 * 1024];
            let mut len = 0u64;
            loop {
                let n = from.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                to.write_all(&buf[..n])?;
                len += n as u64;
            }
            let mut out = [0u8; 16];
            out.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
            Ok::<_, io::Error>((Hash128(out), len))
        })();
        let placed = copied.and_then(|(hash, len)| adopt(&tmp, &self.ref_path(hash, ext)).map(|()| (hash, len)));
        if placed.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        placed
    }

    /// Moves a finished temporary file into the store as the reference `hash` with extension `ext` (one of `ref_ext`,
    /// lower case) and returns its place. `src` must be on the same volume as the store (rename) and must already hold
    /// content whose hash is `hash`: the caller checked. When the store already has the reference, `src` is deleted
    /// instead. On an error `src` is left for the caller to remove.
    pub fn adopt_ref(&self, src: &Path, hash: Hash128, ext: &str) -> io::Result<PathBuf> {
        if ref_ext(ext).is_none() {
            return Err(bad_ext());
        }
        let dest = self.ref_path(hash, ext);
        adopt(src, &dest)?;
        Ok(dest)
    }

    pub fn ref_path(&self, hash: Hash128, ext: &str) -> PathBuf {
        let hex = hash.to_hex();
        self.root.join("ref").join(&hex[..2]).join(format!("{hex}.{ext}"))
    }

    /// Where the compressed picture (a JPEG) of the reference `hash` is kept: `<root>/refpreview/<2 hex>/<hex>.jpg`.
    /// It is named by the reference's hash, not by its own content.
    pub fn ref_preview_path(&self, hash: Hash128) -> PathBuf {
        let hex = hash.to_hex();
        self.root.join("refpreview").join(&hex[..2]).join(format!("{hex}.jpg"))
    }

    /// Moves a finished temporary file (same volume as the store) into the store as the compressed picture of the
    /// reference `hash`; when the store already has one, `src` is deleted instead. The file is not hash-checked: its
    /// name is the reference's hash.
    pub fn adopt_ref_preview(&self, hash: Hash128, src: &Path) -> io::Result<()> {
        adopt(src, &self.ref_preview_path(hash))
    }

    pub fn path(&self, kind: MediaKind, hash: Hash128) -> PathBuf {
        let hex = hash.to_hex();
        self.root
            .join(kind.dir())
            .join(&hex[..2])
            .join(format!("{hex}.{}", kind.ext()))
    }

    pub fn exists(&self, kind: MediaKind, hash: Hash128) -> bool {
        self.path(kind, hash).is_file()
    }

    /// Removes the least recently used files of `kinds` (oldest modification time first) until those kinds together
    /// take at most `max_bytes`; returns the bytes removed. Posters and references are never removed, and neither is a
    /// file in use (served or written within `IN_USE`, or being fetched).
    pub fn evict(&self, kinds: &[MediaKind], max_bytes: u64) -> io::Result<u64> {
        let now = SystemTime::now();
        let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut total = 0u64;
        let mut seen: Vec<MediaKind> = Vec::new();
        for &kind in kinds {
            if kind == MediaKind::Poster || seen.contains(&kind) {
                continue;
            }
            seen.push(kind);
            let Ok(shards) = std::fs::read_dir(self.root.join(kind.dir())) else { continue };
            for shard in shards.flatten() {
                let Ok(entries) = std::fs::read_dir(shard.path()) else { continue };
                for e in entries.flatten() {
                    let name = e.file_name();
                    let Some((hex, ext)) = name.to_str().and_then(|n| n.split_once('.')) else { continue };
                    if ext != kind.ext() || Hash128::from_hex(hex).is_none() {
                        continue;
                    }
                    let Ok(meta) = e.metadata() else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    total += meta.len();
                    files.push((meta.modified().unwrap_or(now), meta.len(), e.path()));
                }
            }
        }
        if total <= max_bytes {
            return Ok(0);
        }
        files.sort_by_key(|f| f.0);
        let mut removed = 0u64;
        for (_, len, path) in files {
            if total <= max_bytes {
                break;
            }
            // read again: a file served or written since the listing is in use now
            let Ok(meta) = std::fs::metadata(&path) else {
                total = total.saturating_sub(len);
                continue;
            };
            if in_use(now, meta.modified().unwrap_or(now)) || self.is_filling(&path) {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    total = total.saturating_sub(len);
                    removed += len;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => total = total.saturating_sub(len),
                Err(_) => {}
            }
        }
        Ok(removed)
    }

    /// Sets the modification time of a served preview or proxy to now when it is older than `IN_USE`, so the cache
    /// keeps what is watched. Costs nothing more for a younger file (`meta` is already read).
    pub(crate) fn touch_served(&self, path: &Path, meta: &std::fs::Metadata) {
        let now = SystemTime::now();
        if meta.modified().is_ok_and(|m| !in_use(now, m)) {
            let _ = std::fs::File::options().write(true).open(path).and_then(|f| f.set_modified(now));
        }
    }
}

/// Moves `src` to `dest` (same volume); when `dest` is already there, `src` is deleted instead. On an error `src` is
/// left for the caller to remove.
fn adopt(src: &Path, dest: &Path) -> io::Result<()> {
    if dest.is_file() {
        return std::fs::remove_file(src);
    }
    std::fs::create_dir_all(dest.parent().expect("store paths have a parent"))?;
    if let Err(e) = std::fs::rename(src, dest) {
        // A concurrent adopter may have placed the same content first.
        if !dest.is_file() {
            return Err(e);
        }
        std::fs::remove_file(src)?;
    }
    Ok(())
}

fn write_once(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    if dest.is_file() {
        return Ok(());
    }
    let parent = dest.parent().expect("store paths have a parent");
    std::fs::create_dir_all(parent)?;
    // Write beside the destination, then rename, so a reader never sees a half-written file.
    let tmp = parent.join(format!(".tmp-{}-{}", std::process::id(), TMP_COUNTER.fetch_add(1, Ordering::Relaxed)));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        // A concurrent writer may have placed the same content first.
        if !dest.is_file() {
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adopt_ref_moves_the_file_under_its_hash_and_keeps_the_first_copy() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let hash = Hash128::of(b"first");
        let first = dir.path().join("a.part");
        std::fs::write(&first, b"first").unwrap();
        let dest = store.adopt_ref(&first, hash, "png").unwrap();
        assert_eq!(dest, store.ref_path(hash, "png"));
        assert_eq!(std::fs::read(&dest).unwrap(), b"first");
        assert!(!first.exists(), "the temporary file is gone");
        // the same reference again: the stored copy stays and the new temporary file is deleted
        let second = dir.path().join("b.part");
        std::fs::write(&second, b"second").unwrap();
        assert_eq!(store.adopt_ref(&second, hash, "png").unwrap(), dest);
        assert_eq!(std::fs::read(&dest).unwrap(), b"first");
        assert!(!second.exists());
        // an extension outside ref_ext is refused and the temporary file is left alone
        let third = dir.path().join("c.part");
        std::fs::write(&third, b"x").unwrap();
        assert_eq!(store.adopt_ref(&third, hash, "../x").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert!(third.exists());
    }
}

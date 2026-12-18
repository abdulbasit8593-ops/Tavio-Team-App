//! Media through the team server: the fetcher a signed-in account's store uses for files it does not have yet (the
//! small pictures of takes and references; and the previews, proxies and pictures of takes from before making moved
//! to the laptop, whose files the server still has), and the background fetch of posters (open project first). The
//! full file of a reference is never fetched: it is on the laptop it was added on (`docs/v2/LAPTOP.md`).

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use takes_core::types::{Hash128, MediaKind};
use takes_media::{Fetcher, Miss, Store};

use crate::remote::{Remote, RemoteError};
use crate::sync::{local, rows_events, SyncEngine};

/// The cache of previews, proxies and pictures on this computer; the least recently used go first.
pub const MEDIA_CACHE_BYTES: u64 = 20 * 1024 * 1024 * 1024;
/// The cache is trimmed after every this many previews or proxies fetched.
const EVICT_EVERY: usize = 50;
/// Posters fetched at once.
const POSTER_THREADS: usize = 4;
/// A poster whose hash check fails this many times in one run is left until the next start.
const POSTER_TRIES: u32 = 3;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn io_error(e: RemoteError) -> io::Error {
    io::Error::other(e.sentence())
}

/// A temporary name beside `dest` (same volume, so the move into the store is a rename) that no store path matches.
fn temp_beside(dest: &Path) -> io::Result<PathBuf> {
    let dir = dest.parent().expect("store paths have a parent");
    std::fs::create_dir_all(dir)?;
    Ok(dir.join(format!(".dl-{}-{}", std::process::id(), TMP_COUNTER.fetch_add(1, Ordering::Relaxed))))
}

/// Downloads into a temporary file, then lets `keep` check it and move it into the store; the temporary file is gone
/// afterwards either way.
fn through_temp(
    dest: &Path,
    download: impl FnOnce(&Path) -> Result<(), RemoteError>,
    keep: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let tmp = temp_beside(dest)?;
    let result = download(&tmp).map_err(io_error).and_then(|()| keep(&tmp));
    let _ = std::fs::remove_file(&tmp);
    result
}

/// The fetcher of one account's store: it asks only that account's server. Posters come whole through `put_verified`;
/// previews, proxies and pictures are streamed to a temporary file and checked (`put_file_verified`), reference files
/// likewise (`put_ref_verified`). After every 50th of them the cache is trimmed to `MEDIA_CACHE_BYTES`. The store is
/// held weakly (it holds the fetcher).
pub fn media_fetcher(remote: Arc<dyn Remote>, store: Arc<Store>) -> Fetcher {
    media_fetcher_with(remote, store, MEDIA_CACHE_BYTES, EVICT_EVERY)
}

/// `media_fetcher` with its cache budget (`max_bytes` of previews and proxies) and how often it trims (after every
/// `every`-th preview or proxy fetched; 0 never).
pub fn media_fetcher_with(remote: Arc<dyn Remote>, store: Arc<Store>, max_bytes: u64, every: usize) -> Fetcher {
    let store = Arc::downgrade(&store);
    let fetched = AtomicUsize::new(0);
    Arc::new(move |miss: &Miss| {
        let store = store.upgrade().ok_or_else(|| io::Error::other("the store is closed"))?;
        match miss {
            Miss::Media(MediaKind::Poster, hash) => {
                let bytes = remote.media(MediaKind::Poster, &hash.to_hex()).map_err(io_error)?;
                store.put_verified(MediaKind::Poster, *hash, &bytes)
            }
            Miss::Media(kind, hash) => {
                through_temp(
                    &store.path(*kind, *hash),
                    |tmp| remote.media_to(*kind, &hash.to_hex(), tmp),
                    |tmp| store.put_file_verified(*kind, *hash, tmp),
                )?;
                if every > 0 && (fetched.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(every) {
                    let _ = store.evict(&[MediaKind::Preview, MediaKind::Proxy, MediaKind::Picture], max_bytes);
                }
                Ok(())
            }
            // the full file of a reference is on the laptop it was added on, and nowhere else
            Miss::Ref(..) => Err(io::Error::new(io::ErrorKind::NotFound, "the reference file is not on this laptop")),
            // the server's compressed picture of a reference (its owner's, or any reference for a manager)
            Miss::RefPreview(hash) => through_temp(
                &store.ref_preview_path(*hash),
                |tmp| remote.ref_preview(&hash.to_hex(), tmp),
                |tmp| store.adopt_ref_preview(*hash, tmp),
            ),
        }
    })
}

/// How one poster fetch ended.
enum Fetched {
    Arrived,
    /// The bytes did not match the hash, or the server refused: counts towards `POSTER_TRIES`.
    Failed,
    /// No answer (offline, session ended): tried again later, not counted.
    NoAnswer(RemoteError),
}

/// Posters that failed in this run, by hash.
#[derive(Default)]
pub(crate) struct PosterFailures(Mutex<HashMap<Hash128, u32>>);

impl PosterFailures {
    fn given_up(&self) -> HashSet<Hash128> {
        let map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        map.iter().filter(|(_, n)| **n >= POSTER_TRIES).map(|(h, _)| *h).collect()
    }

    fn failed(&self, hash: Hash128) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()).entry(hash).or_default() += 1;
    }
}

impl SyncEngine {
    /// Up to `max` videos waiting for their poster, the open project's first, newest first: a file already in the store
    /// is adopted at once; the others are fetched 4 at a time and hash-checked. Every row that got its poster is written
    /// in one transaction and told as one `Event::Gens` per project. Returns how many rows got their poster.
    pub fn fetch_posters_once(&self, max: usize) -> Result<usize, RemoteError> {
        let remote = self.remote()?;
        let store = self.core.store.clone();
        let open = self.core.open_project.load(Ordering::Relaxed);
        let given_up = self.poster_failures.given_up();
        let wanted = self
            .core
            .db
            .read(|db| db.posters_wanted((open != 0).then_some(open), max.saturating_add(given_up.len())))
            .map_err(local)?;
        let mut hashes: Vec<Hash128> = Vec::new();
        for (_, _, hash) in wanted.into_iter().filter(|(_, _, h)| !given_up.contains(h)).take(max) {
            if !hashes.contains(&hash) {
                hashes.push(hash);
            }
        }
        if hashes.is_empty() {
            return Ok(0);
        }
        let (mut arrived, missing): (Vec<Hash128>, Vec<Hash128>) =
            hashes.into_iter().partition(|h| store.exists(MediaKind::Poster, *h));

        // in the order asked: each of the threads takes the next poster
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<(Hash128, Fetched)>> = Mutex::new(Vec::with_capacity(missing.len()));
        std::thread::scope(|scope| {
            for _ in 0..POSTER_THREADS.min(missing.len()) {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(&hash) = missing.get(i) else { return };
                    if self.is_halted() {
                        return;
                    }
                    let outcome = match remote.media(MediaKind::Poster, &hash.to_hex()) {
                        Ok(bytes) => match store.put_verified(MediaKind::Poster, hash, &bytes) {
                            Ok(()) => Fetched::Arrived,
                            Err(e) if e.kind() == io::ErrorKind::InvalidData => Fetched::Failed,
                            Err(e) => Fetched::NoAnswer(RemoteError::Offline(format!("poster not stored: {e}"))),
                        },
                        Err(RemoteError::Api { .. }) => Fetched::Failed,
                        Err(e) => Fetched::NoAnswer(e),
                    };
                    results.lock().unwrap_or_else(|e| e.into_inner()).push((hash, outcome));
                });
            }
        });

        let mut no_answer = None;
        for (hash, outcome) in results.into_inner().unwrap_or_else(|e| e.into_inner()) {
            match outcome {
                Fetched::Arrived => arrived.push(hash),
                Fetched::Failed => self.poster_failures.failed(hash),
                Fetched::NoAnswer(e) => no_answer = no_answer.or(Some(e)),
            }
        }
        if arrived.is_empty() {
            return match no_answer {
                Some(e) => Err(e),
                None => Ok(0),
            };
        }
        let rows = self.write(
            |db| {
                let tx = db.conn().unchecked_transaction()?;
                let mut rows = Vec::new();
                for hash in &arrived {
                    rows.extend(db.poster_arrived(*hash)?);
                }
                tx.commit()?;
                Ok(rows)
            },
            |rows| rows_events(rows),
        )?;
        Ok(rows.len())
    }
}

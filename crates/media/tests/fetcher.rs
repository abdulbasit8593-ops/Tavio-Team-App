use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};
use takes_core::types::{Hash128, MediaKind};
use takes_media::*;

const MIB: usize = 1024 * 1024;

fn bytes_of(size: usize, seed: u8) -> Vec<u8> {
    (0..size).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

fn req(path: &str) -> MediaRequest<'_> {
    MediaRequest { path, range: Some("bytes=0-"), if_none_match: None }
}

/// A store in a temp folder, shared like the app shares it.
fn store() -> (tempfile::TempDir, Arc<Store>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path().join("store")).unwrap());
    (dir, store)
}

/// Sets the file's modification time to `ago` before now.
fn age(path: &std::path::Path, ago: Duration) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - ago).unwrap();
}

#[test]
fn a_miss_is_filled_once_for_many_askers() {
    let (_d, store) = store();
    let bytes = bytes_of(300_000, 1);
    let hash = Hash128::of(&bytes);
    let count = Arc::new(AtomicUsize::new(0));
    let (weak, n, body): (Weak<Store>, _, _) = (Arc::downgrade(&store), count.clone(), bytes.clone());
    store.set_fetcher(Arc::new(move |miss: &Miss| {
        n.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*miss, Miss::Media(MediaKind::Proxy, hash));
        weak.upgrade().unwrap().put_verified(MediaKind::Proxy, hash, &body)
    }));
    let path = format!("proxy/{}.mp4", hash.to_hex());
    let askers: Vec<_> = (0..8)
        .map(|_| {
            let (store, path) = (store.clone(), path.clone());
            std::thread::spawn(move || {
                let r = respond(&store, &req(&path), MEDIA_CHUNK);
                (r.status, read_body(&r.body).unwrap())
            })
        })
        .collect();
    for a in askers {
        let (status, body) = a.join().unwrap();
        assert_eq!(status, 206);
        assert_eq!(body, bytes);
    }
    assert_eq!(count.load(Ordering::SeqCst), 1, "one fetch however many asked");
    // a hit afterwards does not ask again
    assert_eq!(respond(&store, &req(&path), MEDIA_CHUNK).status, 206);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_file_with_the_wrong_hash_is_refused() {
    let (_d, store) = store();
    let hash = Hash128::of(b"the real poster");
    let count = Arc::new(AtomicUsize::new(0));
    let (weak, n) = (Arc::downgrade(&store), count.clone());
    store.set_fetcher(Arc::new(move |_: &Miss| {
        n.fetch_add(1, Ordering::SeqCst);
        weak.upgrade().unwrap().put_verified(MediaKind::Poster, hash, b"something else")
    }));
    let path = format!("poster/{}.webp", hash.to_hex());
    assert_eq!(respond(&store, &req(&path), MEDIA_CHUNK).status, 404);
    assert!(!store.exists(MediaKind::Poster, hash));
    // nothing at all landed beside it, not even a temporary file
    let dir = store.path(MediaKind::Poster, hash).parent().unwrap().to_path_buf();
    assert!(!dir.exists() || std::fs::read_dir(&dir).unwrap().count() == 0);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    // asking again tries again
    assert_eq!(respond(&store, &req(&path), MEDIA_CHUNK).status, 404);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    // put_verified itself: InvalidData and nothing written
    let e = store.put_verified(MediaKind::Poster, hash, b"other").unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    assert!(!store.exists(MediaKind::Poster, hash));
    store.put_verified(MediaKind::Poster, hash, b"the real poster").unwrap();
    assert_eq!(std::fs::read(store.path(MediaKind::Poster, hash)).unwrap(), b"the real poster");
}

#[test]
fn without_a_fetcher_a_miss_is_404_as_before() {
    let (_d, store) = store();
    let hash = Hash128::of(b"never stored");
    let miss = Miss::Media(MediaKind::Proxy, hash);
    assert!(!store.fill(&miss));
    assert_eq!(respond(&store, &req(&format!("proxy/{}.mp4", hash.to_hex())), MEDIA_CHUNK).status, 404);
    assert_eq!(respond(&store, &req(&format!("ref/{}.png", hash.to_hex())), MEDIA_CHUNK).status, 404);
    // a stored file still answers
    let stored = store.put_bytes(MediaKind::Proxy, b"here").unwrap();
    assert_eq!(respond(&store, &req(&format!("proxy/{}.mp4", stored.to_hex())), MEDIA_CHUNK).status, 206);
}

#[test]
fn a_reference_miss_is_filled_through_a_checked_temporary_file() {
    let (dir, store) = store();
    let bytes = bytes_of(50_000, 7);
    let hash = Hash128::of(&bytes);
    let src_dir = dir.path().to_path_buf();
    let weak = Arc::downgrade(&store);
    store.set_fetcher(Arc::new(move |miss: &Miss| {
        let Miss::Ref(h, ext) = miss else { panic!("a reference was asked for") };
        assert_eq!((*h, ext.as_str()), (hash, "png"));
        let tmp = src_dir.join("dl.part");
        std::fs::write(&tmp, &bytes).unwrap();
        weak.upgrade().unwrap().put_ref_verified(*h, ext, &tmp)
    }));
    let r = respond(&store, &req(&format!("ref/{}.png", hash.to_hex())), MEDIA_CHUNK);
    assert_eq!((r.status, read_body(&r.body).unwrap().len()), (206, 50_000));
    assert!(!dir.path().join("dl.part").exists(), "the temporary file moved into the store");

    // the wrong content is refused and nothing lands
    let bad = dir.path().join("bad.part");
    std::fs::write(&bad, b"not it").unwrap();
    let other = Hash128::of(b"expected");
    assert_eq!(store.put_ref_verified(other, "png", &bad).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(!store.ref_path(other, "png").exists());
    assert_eq!(store.put_ref_verified(other, "../x", &bad).unwrap_err().kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_hanging_fetch_does_not_hang_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path().join("store")).unwrap().with_fill_wait(Duration::from_millis(150)));
    let bytes = bytes_of(1000, 3);
    let hash = Hash128::of(&bytes);
    let (weak, body) = (Arc::downgrade(&store), bytes.clone());
    store.set_fetcher(Arc::new(move |_: &Miss| {
        std::thread::sleep(Duration::from_millis(1500));
        weak.upgrade().unwrap().put_verified(MediaKind::Preview, hash, &body)
    }));
    let path = format!("preview/{}.mp4", hash.to_hex());
    let (s2, p2) = (store.clone(), path.clone());
    let leader = std::thread::spawn(move || respond(&s2, &req(&p2), MEDIA_CHUNK).status);
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    assert_eq!(respond(&store, &req(&path), MEDIA_CHUNK).status, 404, "a waiter gives up after the fill wait");
    assert!(started.elapsed() < Duration::from_millis(1000), "{:?}", started.elapsed());
    assert_eq!(leader.join().unwrap(), 206, "the request that runs the fetch gets the file");
}

#[test]
fn the_cache_drops_the_least_recently_used() {
    let (_d, store) = store();
    let mut proxies = Vec::new();
    for (seed, hours) in [(1u8, 3u64), (2, 2), (3, 1)] {
        let h = store.put_bytes(MediaKind::Proxy, &bytes_of(MIB, seed)).unwrap();
        age(&store.path(MediaKind::Proxy, h), Duration::from_secs(hours * 3600));
        proxies.push(h);
    }
    let poster = store.put_bytes(MediaKind::Poster, &bytes_of(MIB, 9)).unwrap();
    age(&store.path(MediaKind::Poster, poster), Duration::from_secs(10 * 3600));
    let reference = store.put_ref_bytes(&bytes_of(MIB, 10), "png").unwrap();
    age(&store.ref_path(reference, "png"), Duration::from_secs(10 * 3600));

    assert_eq!(store.evict(&[MediaKind::Preview, MediaKind::Proxy], 2 * MIB as u64).unwrap(), MIB as u64);
    assert!(!store.exists(MediaKind::Proxy, proxies[0]), "the oldest proxy is gone");
    assert!(store.exists(MediaKind::Proxy, proxies[1]) && store.exists(MediaKind::Proxy, proxies[2]));
    assert!(store.exists(MediaKind::Poster, poster), "posters stay");
    assert!(store.ref_path(reference, "png").is_file(), "references stay");
    // within the budget: nothing goes
    assert_eq!(store.evict(&[MediaKind::Preview, MediaKind::Proxy], 2 * MIB as u64).unwrap(), 0);

    // serving the 2 h one makes the 1 h one the next to go
    let two_hours = format!("proxy/{}.mp4", proxies[1].to_hex());
    assert_eq!(respond(&store, &req(&two_hours), MEDIA_CHUNK).status, 206);
    let touched = std::fs::metadata(store.path(MediaKind::Proxy, proxies[1])).unwrap().modified().unwrap();
    assert!(SystemTime::now().duration_since(touched).unwrap() < Duration::from_secs(60), "serving touched it");
    assert_eq!(store.evict(&[MediaKind::Preview, MediaKind::Proxy], MIB as u64).unwrap(), MIB as u64);
    assert!(store.exists(MediaKind::Proxy, proxies[1]));
    assert!(!store.exists(MediaKind::Proxy, proxies[2]));

    // a poster asked to go stays all the same, and so does a file used within the last hour
    assert_eq!(store.evict(&[MediaKind::Poster, MediaKind::Proxy], 0).unwrap(), 0);
    assert!(store.exists(MediaKind::Poster, poster));
    assert!(store.exists(MediaKind::Proxy, proxies[1]));
}

#[test]
fn a_recent_file_is_not_touched_when_served() {
    let (_d, store) = store();
    let h = store.put_bytes(MediaKind::Proxy, b"fresh").unwrap();
    let file = store.path(MediaKind::Proxy, h);
    age(&file, Duration::from_secs(1800));
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(respond(&store, &req(&format!("proxy/{}.mp4", h.to_hex())), MEDIA_CHUNK).status, 206);
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), before, "younger than an hour: left alone");
}

#[test]
fn a_file_over_two_pieces_is_checked_whole_before_it_moves_in() {
    // the hash is read in 256 KB pieces: 700 KB spans three of them, the last one short
    let (dir, store) = store();
    let bytes = bytes_of(700 * 1024, 4);
    let hash = Hash128::of(&bytes);
    let src = dir.path().join("proxy.part");
    std::fs::write(&src, &bytes).unwrap();
    store.put_file_verified(MediaKind::Proxy, hash, &src).unwrap();
    assert_eq!(std::fs::read(store.path(MediaKind::Proxy, hash)).unwrap(), bytes);
    assert!(!src.exists(), "moved, not copied");

    // one byte changed in the last piece: refused, nothing lands, the source is left for the caller
    let mut changed = bytes_of(700 * 1024, 5);
    let expected = Hash128::of(&changed);
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(&src, &changed).unwrap();
    assert_eq!(store.put_file_verified(MediaKind::Proxy, expected, &src).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(!store.exists(MediaKind::Proxy, expected));
    assert!(src.exists());
    // a change in the first piece likewise
    let mut first = bytes_of(700 * 1024, 5);
    first[0] ^= 1;
    std::fs::write(&src, &first).unwrap();
    assert_eq!(store.put_file_verified(MediaKind::Proxy, expected, &src).unwrap_err().kind(), io::ErrorKind::InvalidData);
}

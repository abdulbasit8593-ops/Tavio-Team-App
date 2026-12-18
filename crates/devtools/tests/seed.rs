use std::path::{Path, PathBuf};

use takes_client_db::{Db, Filter};
use takes_core::tile::{decode_tiles, FLAG_POSTER};
use takes_core::types::{MediaKind, Status};
use takes_devtools::{seed, SeedOptions};
use takes_media::Store;

/// Two samples with two small posters each, plus two small files standing in for the MP4s.
fn make_samples(dir: &Path) -> PathBuf {
    let mut entries = Vec::new();
    for s in 0..2u32 {
        let mut posters = Vec::new();
        for p in 0..2u32 {
            let name = format!("s{s}_p{p}.webp");
            let img = image::RgbaImage::from_fn(48, 80, |x, y| {
                let k = s * 2 + p;
                image::Rgba([
                    ((x * 5 + k * 60) % 256) as u8,
                    ((y * 3 + k * 40) % 256) as u8,
                    ((x * y + k * 90) % 256) as u8,
                    255,
                ])
            });
            img.save(dir.join(&name)).unwrap();
            posters.push(name);
        }
        std::fs::write(dir.join(format!("s{s}_proxy.mp4")), format!("proxy {s}")).unwrap();
        std::fs::write(dir.join(format!("s{s}_preview.mp4")), format!("preview {s}")).unwrap();
        entries.push(serde_json::json!({
            "name": format!("s{s}"), "w": 720 + s * 100, "h": 1280, "duration_ms": 5000 + s * 1000,
            "has_audio": s == 0, "proxy": format!("s{s}_proxy.mp4"), "preview": format!("s{s}_preview.mp4"),
            "posters": posters,
        }));
    }
    let path = dir.join("samples.json");
    std::fs::write(&path, serde_json::to_vec(&entries).unwrap()).unwrap();
    path
}

fn fresh() -> (tempfile::TempDir, Db, Store, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let samples = make_samples(dir.path());
    let store = Store::open(dir.path().join("store")).unwrap();
    (dir, Db::open_in_memory().unwrap(), store, samples)
}

#[test]
fn seeds_the_expected_shape() {
    let (_dir, mut db, store, samples) = fresh();
    let rep = seed(&mut db, &store, &samples, &SeedOptions { items: 1000, seed: 7 }).unwrap();
    assert_eq!(rep.projects, 8);
    assert_eq!(rep.generations, 1000 + 64 + 48 + 37 + 29 + 18 + 60 + 41);
    assert!(rep.refs > 0);
    let cards = db.list_projects(false).unwrap();
    assert_eq!(cards.len(), 7);
    assert_eq!(cards[0].name, "Speed proof");
    let speed = cards.iter().find(|c| c.name == "Speed proof").unwrap();
    assert_eq!((speed.count, speed.running), (1000, 2));
    let tiles = decode_tiles(&db.tile_index(speed.id, &Filter::default()).unwrap()).unwrap();
    assert!(tiles.windows(2).all(|w| w[0].created_at >= w[1].created_at));
    let failed = tiles.iter().filter(|t| t.status == Status::Failed as u8).count();
    assert!((20..=75).contains(&failed), "{failed}");
    let done: Vec<_> = tiles.iter().filter(|t| t.status == Status::Done as u8).collect();
    for t in &done {
        assert_ne!(t.flags & FLAG_POSTER, 0);
        assert!(store.exists(MediaKind::Poster, t.poster));
        assert!((5..=25).contains(&t.thumbhash.len()));
    }
    let unique: std::collections::HashSet<_> = done.iter().map(|t| t.thumbhash.clone()).collect();
    assert!(unique.len() > 60, "{}", unique.len());
    assert_eq!(db.list_projects(true).unwrap().len(), 1);

    // Progress proof: 60 videos, the newest 50 running, all 480x854.
    let pp = cards.iter().find(|c| c.name == "Progress proof").unwrap();
    let (n, running, odd): (i64, i64, i64) = db
        .conn()
        .query_row(
            "SELECT COUNT(*), SUM(state = 1), SUM(width != 480 OR height != 854) FROM generations WHERE project_id = ?1",
            [pp.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((n, running, odd), (60, 50, 0));
    let mut st = db.conn().prepare("SELECT state, progress FROM generations WHERE project_id = ?1 ORDER BY created_at DESC, id DESC").unwrap();
    let rows: Vec<(i64, i64)> = st.query_map([pp.id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
    for (k, (state, progress)) in rows.iter().enumerate() {
        if k < 50 {
            assert_eq!((*state, *progress), (1, ((k * 7) % 100) as i64));
        } else {
            assert_eq!(*state, 2);
        }
    }

    // Every params_json is complete.
    let mut st = db.conn().prepare("SELECT params, mode FROM generations").unwrap();
    let all: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(all.len() as u32, rep.generations);
    for (params, mode) in &all {
        let v: serde_json::Value = serde_json::from_str(params).unwrap();
        for key in ["v", "model", "mode", "duration", "aspect_ratio", "resolution", "sound"] {
            assert!(v.get(key).is_some(), "{key} missing in {params}");
        }
        assert_eq!((v["v"].as_i64(), v["model"].as_str(), v["mode"].as_str()), (Some(1), Some("seedance-2.5"), Some(mode.as_str())));
        assert!(v["duration"].as_i64().unwrap() > 0);
        assert!(v["sound"].is_boolean());
        assert!(["480p", "720p"].contains(&v["resolution"].as_str().unwrap()));
        let ratio = v["aspect_ratio"].as_str().unwrap();
        if mode == "frames" || mode == "edit" {
            assert_eq!(ratio, "auto");
        } else {
            assert!(["9:16", "16:9", "1:1", "3:4", "4:3", "21:9"].contains(&ratio), "{ratio}");
        }
    }

    // References by mode.
    let mut seen = std::collections::HashSet::new();
    for (id, mode, prompt) in all_modes(&db) {
        let refs = refs_of(&db, id);
        seen.insert(mode.clone());
        let count = |role: &str| refs.iter().filter(|r| r.0 == role).count();
        match mode.as_str() {
            "refs" => {
                assert!((2..=4).contains(&count("image")), "{refs:?}");
                assert_eq!(refs.len(), count("image"));
            }
            "text" => assert!(refs.is_empty()),
            "frames" => {
                assert_eq!(count("start"), 1);
                assert_eq!(count("end"), usize::from(prompt.contains("end frame")));
                assert_eq!(refs.len(), count("start") + count("end"));
            }
            "edit" => {
                assert_eq!((count("source"), count("image"), refs.len()), (1, 1, 2));
                let src = refs.iter().find(|r| r.0 == "source").unwrap();
                assert_eq!(src.1, "video");
                assert!(src.2 > 0);
            }
            other => panic!("{other}"),
        }
        for (_, kind, _, thumb) in &refs {
            if kind == "image" {
                assert!(store.exists(MediaKind::Poster, takes_core::types::Hash128::from_hex(thumb).unwrap()));
            }
        }
    }
    assert_eq!(seen.len(), 4);

    // Every reference file and every video thumbnail is in the store.
    let mut st = db.conn().prepare("SELECT kind, ext, lower(hex(hash)), lower(hex(thumb_hash)) FROM ref_files").unwrap();
    let files: Vec<(String, String, String, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(|r| r.unwrap()).collect();
    assert!(!files.is_empty());
    for (kind, ext, hash, thumb) in &files {
        let h = takes_core::types::Hash128::from_hex(hash).unwrap();
        assert!(store.ref_path(h, ext).is_file(), "{hash}");
        if kind == "video" {
            assert!(store.exists(MediaKind::Poster, takes_core::types::Hash128::from_hex(thumb).unwrap()), "{thumb}");
        }
    }

    // The composer would accept every seeded row as a request (Reuse puts a valid request back).
    let manifest = takes_core::manifest::builtin_models().remove(0);
    let caps: Vec<String> = ["return_last_frame", "web_search"].iter().map(|c| c.to_string()).collect();
    let mut st = db.conn().prepare("SELECT id, mode, prompt, params FROM generations").unwrap();
    let rows: Vec<(i64, String, String, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(|r| r.unwrap()).collect();
    for (id, mode, prompt, params) in rows {
        let refs = refs_of(&db, id)
            .into_iter()
            .map(|(role, kind, duration_ms, _)| takes_core::manifest::RefMeta { role, kind, duration_ms: duration_ms as u32 })
            .collect();
        let params = serde_json::from_str::<serde_json::Value>(&params).unwrap().as_object().unwrap().clone();
        let req = takes_core::manifest::Request { mode, prompt, params, refs };
        if let Err(p) = takes_core::manifest::normalize(&manifest, &caps, &req) {
            panic!("row {id} ({}): {} {}", req.mode, p.code, p.message);
        }
    }

    // Seeded history is never touched by the simulator.
    let outbox: i64 = db.conn().query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0)).unwrap();
    let keyed: i64 = db.conn().query_row("SELECT COUNT(*) FROM generations WHERE client_key IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!((outbox, keyed), (0, 0));
}

fn all_modes(db: &Db) -> Vec<(i64, String, String)> {
    let mut st = db.conn().prepare("SELECT id, mode, prompt FROM generations").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect()
}

/// (role, kind, duration_ms, thumb hex) of a generation's references, in role and ord order.
fn refs_of(db: &Db, id: i64) -> Vec<(String, String, i64, String)> {
    let mut st = db
        .conn()
        .prepare(
            "SELECT g.role, f.kind, f.duration_ms, lower(hex(f.thumb_hash)) FROM generation_refs g JOIN ref_files f ON f.id = g.ref_id
             WHERE g.generation_id = ?1 ORDER BY g.role, g.ord",
        )
        .unwrap();
    st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(|r| r.unwrap()).collect()
}

fn speed_rows(db: &Db) -> Vec<(String, i64, i64)> {
    let id = db.list_projects(false).unwrap().iter().find(|c| c.name == "Speed proof").unwrap().id;
    let mut st = db
        .conn()
        .prepare("SELECT prompt, state, width FROM generations WHERE project_id = ?1 ORDER BY created_at DESC, id DESC")
        .unwrap();
    st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect()
}

#[test]
fn the_same_seed_gives_the_same_rows() {
    let (_d1, mut a, store_a, samples_a) = fresh();
    let (_d2, mut b, store_b, samples_b) = fresh();
    seed(&mut a, &store_a, &samples_a, &SeedOptions { items: 300, seed: 7 }).unwrap();
    seed(&mut b, &store_b, &samples_b, &SeedOptions { items: 300, seed: 7 }).unwrap();
    let (ra, rb) = (speed_rows(&a), speed_rows(&b));
    assert_eq!(ra.len(), 300);
    assert_eq!(ra, rb);
    let first_refs = |db: &Db| -> Vec<Vec<(String, String, i64, String)>> {
        let id = db.list_projects(false).unwrap().iter().find(|c| c.name == "Speed proof").unwrap().id;
        let mut st = db.conn().prepare("SELECT id FROM generations WHERE project_id = ?1 ORDER BY id LIMIT 50").unwrap();
        let ids: Vec<i64> = st.query_map([id], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        ids.into_iter().map(|i| refs_of(db, i)).collect()
    };
    assert_eq!(first_refs(&a), first_refs(&b));
    assert!(first_refs(&a).iter().any(|r| !r.is_empty()));
}

#[test]
fn a_database_with_projects_is_refused() {
    let (_dir, mut db, store, samples) = fresh();
    let opt = SeedOptions { items: 50, seed: 7 };
    seed(&mut db, &store, &samples, &opt).unwrap();
    let err = seed(&mut db, &store, &samples, &opt).unwrap_err();
    assert!(err.to_string().contains("database is not empty"), "{err}");
}

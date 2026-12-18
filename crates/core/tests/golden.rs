use takes_core::tile::*;
use takes_core::types::*;

fn records() -> Vec<TileRecord> {
    vec![
        TileRecord {
            id: 1,
            created_at: 1_794_000_000,
            aspect: 0.5625,
            duration_ds: 100,
            status: Status::Done as u8,
            flags: 30,
            resolution: Resolution::P480 as u8,
            progress: 100,
            reason: 0,
            poster: Hash128(std::array::from_fn(|i| i as u8)),
            thumbhash: (1..=21).collect(),
        },
        TileRecord {
            id: 2,
            created_at: 1_793_990_000,
            aspect: 16.0 / 9.0,
            duration_ds: 50,
            status: Status::Running as u8,
            flags: 0,
            resolution: Resolution::P720 as u8,
            progress: 42,
            reason: 0,
            poster: Hash128([0; 16]),
            thumbhash: vec![],
        },
        TileRecord {
            id: 3,
            created_at: 1_793_900_000,
            aspect: 1.0,
            duration_ds: 150,
            status: Status::Failed as u8,
            flags: 0,
            resolution: Resolution::P480 as u8,
            progress: 0,
            reason: 0,
            poster: Hash128([0; 16]),
            thumbhash: vec![],
        },
    ]
}

#[test]
fn matches_golden_fixture() {
    let bytes = encode_tiles(&records());
    assert_eq!(bytes.len(), 208);
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/tile_index_v1.bin");
    if std::env::var("UPDATE_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &bytes).unwrap();
    }
    let golden = std::fs::read(&path).expect("fixture missing; run with UPDATE_FIXTURES=1");
    assert_eq!(bytes, golden);
    assert_eq!(decode_tiles(&golden).unwrap(), records());
}

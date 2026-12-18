//! Tile index binary format (little-endian): a 16-byte header, then fixed 64-byte records.

use crate::types::Hash128;

pub const TILE_HEADER: usize = 16;
pub const TILE_RECORD: usize = 64;
pub const THUMB_MAX: usize = 28;
pub const DEFAULT_ASPECT: f32 = 0.5625;
pub const FLAG_DOWNLOADED: u8 = 1;
pub const FLAG_AUDIO: u8 = 2;
pub const FLAG_POSTER: u8 = 4;
pub const FLAG_PREVIEW: u8 = 8;
pub const FLAG_PROXY: u8 = 16;
/// The take waits for its maker's laptop: the app there is closed or offline (`docs/v2/LAPTOP.md`).
pub const FLAG_WAITING: u8 = 32;
/// The full file of this finished take is not on this laptop: it is on the laptop that made it (another person's, or
/// another laptop of this person). The tile says so with a small mark.
pub const FLAG_ELSEWHERE: u8 = 64;
/// With `FLAG_ELSEWHERE`: its maker also sent the full file to their own Google Drive.
pub const FLAG_IN_DRIVE: u8 = 128;
pub const REASON_NONE: u8 = 0;
pub const REASON_REFUSED: u8 = 1;
pub const REASON_TIMED_OUT: u8 = 2;
pub const REASON_OTHER: u8 = 3;
pub const REASON_REAL_PERSON: u8 = 4;
pub const REASON_CANCELLED: u8 = 5;

const MAGIC: &[u8; 4] = b"TKIX";
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct TileRecord {
    pub id: u32,
    pub created_at: u32,
    pub aspect: f32,
    /// Duration in tenths of a second.
    pub duration_ds: u16,
    /// The stored state byte; unknown values pass through.
    pub status: u8,
    pub flags: u8,
    /// The stored resolution byte; unknown values pass through.
    pub resolution: u8,
    /// 0-100.
    pub progress: u8,
    /// Why a failed video failed (REASON_*), 0 when it did not fail. Byte 19 of the record.
    pub reason: u8,
    pub poster: Hash128,
    /// At most THUMB_MAX bytes; longer ones are stored as empty.
    pub thumbhash: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TileError {
    BadMagic,
    BadVersion(u32),
    BadLength,
}

pub fn encode_tiles(records: &[TileRecord]) -> Vec<u8> {
    let mut out = vec![0u8; TILE_HEADER + records.len() * TILE_RECORD];
    out[0..4].copy_from_slice(MAGIC);
    out[4..8].copy_from_slice(&VERSION.to_le_bytes());
    out[8..12].copy_from_slice(&(records.len() as u32).to_le_bytes());
    out[12..16].copy_from_slice(&(TILE_RECORD as u32).to_le_bytes());
    for (i, r) in records.iter().enumerate() {
        let rec = &mut out[TILE_HEADER + i * TILE_RECORD..][..TILE_RECORD];
        rec[0..4].copy_from_slice(&r.id.to_le_bytes());
        rec[4..8].copy_from_slice(&r.created_at.to_le_bytes());
        rec[8..12].copy_from_slice(&r.aspect.to_le_bytes());
        rec[12..14].copy_from_slice(&r.duration_ds.to_le_bytes());
        rec[14] = r.status;
        rec[15] = r.flags;
        rec[16] = r.resolution;
        rec[17] = r.progress;
        let thumb: &[u8] = if r.thumbhash.len() <= THUMB_MAX {
            &r.thumbhash
        } else {
            &[]
        };
        rec[18] = thumb.len() as u8;
        rec[19] = r.reason;
        rec[20..36].copy_from_slice(&r.poster.0);
        rec[36..36 + thumb.len()].copy_from_slice(thumb);
    }
    out
}

pub fn decode_tiles(bytes: &[u8]) -> Result<Vec<TileRecord>, TileError> {
    if bytes.len() < TILE_HEADER {
        return Err(TileError::BadLength);
    }
    if &bytes[0..4] != MAGIC {
        return Err(TileError::BadMagic);
    }
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let version = u32_at(4);
    if version != VERSION {
        return Err(TileError::BadVersion(version));
    }
    let count = u32_at(8) as usize;
    if u32_at(12) as usize != TILE_RECORD {
        return Err(TileError::BadLength);
    }
    let expected = count
        .checked_mul(TILE_RECORD)
        .and_then(|n| n.checked_add(TILE_HEADER))
        .ok_or(TileError::BadLength)?;
    if bytes.len() != expected {
        return Err(TileError::BadLength);
    }
    bytes[TILE_HEADER..]
        .chunks_exact(TILE_RECORD)
        .map(|rec| {
            let thumb_len = rec[18] as usize;
            if thumb_len > THUMB_MAX {
                return Err(TileError::BadLength);
            }
            Ok(TileRecord {
                id: u32::from_le_bytes(rec[0..4].try_into().unwrap()),
                created_at: u32::from_le_bytes(rec[4..8].try_into().unwrap()),
                aspect: f32::from_le_bytes(rec[8..12].try_into().unwrap()),
                duration_ds: u16::from_le_bytes(rec[12..14].try_into().unwrap()),
                status: rec[14],
                flags: rec[15],
                resolution: rec[16],
                progress: rec[17],
                reason: rec[19],
                poster: Hash128(rec[20..36].try_into().unwrap()),
                thumbhash: rec[36..36 + thumb_len].to_vec(),
            })
        })
        .collect()
}

/// width / height, DEFAULT_ASPECT when either is 0.
pub fn aspect_of(width: u32, height: u32) -> f32 {
    if width == 0 || height == 0 {
        DEFAULT_ASPECT
    } else {
        width as f32 / height as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::*;

    fn sample() -> TileRecord {
        TileRecord {
            id: 7,
            created_at: 1_800_000_000,
            aspect: 0.5625,
            duration_ds: 100,
            status: Status::Done as u8,
            flags: FLAG_POSTER | FLAG_AUDIO,
            resolution: Resolution::P720 as u8,
            progress: 100,
            reason: 0,
            poster: Hash128([0xAB; 16]),
            thumbhash: vec![1, 2, 3],
        }
    }

    #[test]
    fn layout_is_exact() {
        let r = sample();
        let b = encode_tiles(&[r.clone()]);
        assert_eq!(b.len(), 16 + 64);
        assert_eq!(&b[0..4], b"TKIX");
        assert_eq!(&b[4..8], &1u32.to_le_bytes());
        assert_eq!(&b[8..12], &1u32.to_le_bytes());
        assert_eq!(&b[12..16], &64u32.to_le_bytes());
        let rec = &b[16..];
        assert_eq!(&rec[0..4], &7u32.to_le_bytes());
        assert_eq!(&rec[4..8], &1_800_000_000u32.to_le_bytes());
        assert_eq!(&rec[8..12], &0.5625f32.to_le_bytes());
        assert_eq!(&rec[12..14], &100u16.to_le_bytes());
        assert_eq!(
            [rec[14], rec[15], rec[16], rec[17], rec[18], rec[19]],
            [2, 6, 1, 100, 3, 0]
        );
        assert_eq!(&rec[20..36], &[0xAB; 16]);
        assert_eq!(&rec[36..39], &[1, 2, 3]);
        assert!(rec[39..64].iter().all(|&x| x == 0));
        assert_eq!(decode_tiles(&b).unwrap(), vec![r]);
    }

    #[test]
    fn unknown_bytes_and_the_reason_survive() {
        let mut r = sample();
        (r.status, r.resolution, r.reason) = (9, 7, REASON_TIMED_OUT);
        let b = encode_tiles(&[r.clone()]);
        assert_eq!((b[16 + 14], b[16 + 16], b[16 + 19]), (9, 7, 2));
        assert_eq!(decode_tiles(&b).unwrap(), vec![r]);
    }

    #[test]
    fn rejects_damaged_input() {
        assert!(matches!(decode_tiles(b"abc"), Err(TileError::BadLength)));
        let mut b = encode_tiles(&[]);
        assert_eq!(decode_tiles(&b).unwrap().len(), 0);
        b[0] = b'X';
        assert!(matches!(decode_tiles(&b), Err(TileError::BadMagic)));
        let mut v = encode_tiles(&[]);
        v[4] = 2;
        assert!(matches!(decode_tiles(&v), Err(TileError::BadVersion(2))));
        let mut t = encode_tiles(&[]);
        t[8] = 1; // says one record, has none
        assert!(matches!(decode_tiles(&t), Err(TileError::BadLength)));
    }

    #[test]
    fn long_thumbhash_is_dropped() {
        let mut r = sample();
        r.thumbhash = vec![9; 29];
        assert_eq!(
            decode_tiles(&encode_tiles(&[r])).unwrap()[0]
                .thumbhash
                .len(),
            0
        );
    }

    #[test]
    fn aspect_falls_back() {
        assert_eq!(aspect_of(720, 1280), 0.5625);
        assert_eq!(aspect_of(0, 1280), DEFAULT_ASPECT);
        assert_eq!(aspect_of(720, 0), DEFAULT_ASPECT);
    }
}

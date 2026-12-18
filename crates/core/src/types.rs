//! Shared domain types.

/// Job status; the discriminant is the byte stored in the tile index.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Queued = 0,
    Running = 1,
    Done = 2,
    Failed = 3,
    Cancelled = 4,
    Submitting = 5,
    Downloading = 6,
    Processing = 7,
}

/// The states of a video still in progress: queued, running, submitting, downloading, processing.
pub const ACTIVE_STATES: [u8; 5] = [0, 1, 5, 6, 7];

pub fn is_active(state: u8) -> bool {
    ACTIVE_STATES.contains(&state)
}

impl TryFrom<u8> for Status {
    type Error = u8;
    fn try_from(v: u8) -> Result<Self, u8> {
        match v {
            0 => Ok(Status::Queued),
            1 => Ok(Status::Running),
            2 => Ok(Status::Done),
            3 => Ok(Status::Failed),
            4 => Ok(Status::Cancelled),
            5 => Ok(Status::Submitting),
            6 => Ok(Status::Downloading),
            7 => Ok(Status::Processing),
            other => Err(other),
        }
    }
}

/// Output size; the discriminant is the byte stored in the tile index (`manifest::size_byte_for`). 0 to 9 are a
/// video's sizes (9: a size with no name of its own, or none), 10 to 29 a picture's (29: the same for a picture).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    P480 = 0,
    P720 = 1,
    P1080 = 2,
    P360 = 3,
    P540 = 4,
    P512 = 5,
    P768 = 6,
    V2K = 7,
    V4K = 8,
    VideoOther = 9,
    K1 = 10,
    K1_5 = 11,
    K2 = 12,
    K4 = 13,
    K0_5 = 14,
    K3 = 15,
    K8 = 16,
    Mp1 = 17,
    Mp2 = 18,
    Mp3 = 19,
    Mp4 = 20,
    Sq768 = 21,
    PictureOther = 29,
}

impl TryFrom<u8> for Resolution {
    type Error = u8;
    fn try_from(v: u8) -> Result<Self, u8> {
        use Resolution::*;
        const ALL: [Resolution; 23] =
            [P480, P720, P1080, P360, P540, P512, P768, V2K, V4K, VideoOther, K1, K1_5, K2, K4, K0_5, K3, K8, Mp1, Mp2, Mp3, Mp4, Sq768, PictureOther];
        ALL.into_iter().find(|r| *r as u8 == v).ok_or(v)
    }
}

/// 128-bit content hash (first 16 bytes of blake3).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hash128(pub [u8; 16]);

impl Hash128 {
    pub fn of(bytes: &[u8]) -> Hash128 {
        let full = blake3::hash(bytes);
        let mut out = [0u8; 16];
        out.copy_from_slice(&full.as_bytes()[..16]);
        Hash128(out)
    }

    /// 32 lowercase hex characters.
    pub fn to_hex(&self) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(32);
        for b in self.0 {
            s.push(DIGITS[(b >> 4) as usize] as char);
            s.push(DIGITS[(b & 15) as usize] as char);
        }
        s
    }

    /// Exactly 32 characters of 0-9a-f, else None.
    pub fn from_hex(s: &str) -> Option<Hash128> {
        let bytes = s.as_bytes();
        if bytes.len() != 32 {
            return None;
        }
        let nibble = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        let mut out = [0u8; 16];
        for (i, pair) in bytes.chunks_exact(2).enumerate() {
            out[i] = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Some(Hash128(out))
    }
}

/// `Hash128::of` for content that arrives in pieces: feed the pieces in order, then `finish`.
#[derive(Default)]
pub struct Hash128Hasher(blake3::Hasher);

impl Hash128Hasher {
    pub fn new() -> Hash128Hasher {
        Hash128Hasher(blake3::Hasher::new())
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(&self) -> Hash128 {
        let mut out = [0u8; 16];
        out.copy_from_slice(&self.0.finalize().as_bytes()[..16]);
        Hash128(out)
    }
}

/// The files made from a result. A video has a poster, a hover preview and a proxy; a picture has a poster and a
/// `Picture` (the picture to look at: a WebP, its long side at most 2048 px).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Poster,
    Preview,
    Proxy,
    Picture,
}

impl MediaKind {
    pub fn dir(self) -> &'static str {
        match self {
            MediaKind::Poster => "poster",
            MediaKind::Preview => "preview",
            MediaKind::Proxy => "proxy",
            MediaKind::Picture => "picture",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            MediaKind::Poster | MediaKind::Picture => "webp",
            MediaKind::Preview | MediaKind::Proxy => "mp4",
        }
    }

    /// The media type the file is served with.
    pub fn content_type(self) -> &'static str {
        match self {
            MediaKind::Poster | MediaKind::Picture => "image/webp",
            MediaKind::Preview | MediaKind::Proxy => "video/mp4",
        }
    }

    pub fn parse(dir: &str) -> Option<MediaKind> {
        match dir {
            "poster" => Some(MediaKind::Poster),
            "preview" => Some(MediaKind::Preview),
            "proxy" => Some(MediaKind::Proxy),
            "picture" => Some(MediaKind::Picture),
            _ => None,
        }
    }
}

/// The extension and media type of a picture, told by its first bytes (a name or a server's word is not trusted): PNG,
/// JPEG or WebP. `None` for anything else, a page or a video for example.
pub fn picture_type(first_bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if first_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(("png", "image/png"))
    } else if first_bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if first_bytes.len() >= 12 && first_bytes.starts_with(b"RIFF") && &first_bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// The picture type of the file at `path`, read from its first bytes (`picture_type`); `None` when it is no picture or
/// cannot be read.
pub fn picture_type_of(path: &std::path::Path) -> Option<(&'static str, &'static str)> {
    use std::io::Read;
    let mut head = [0u8; 12];
    let mut read = 0;
    let mut file = std::fs::File::open(path).ok()?;
    while read < head.len() {
        match file.read(&mut head[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return None,
        }
    }
    picture_type(&head[..read])
}

/// The media type a result's original is served with, by the extension it is stored under: `mp4` (a video) or a
/// picture's `png`, `jpg` or `webp`. Anything else reads as `mp4`.
pub fn original_type(ext: &str) -> (&'static str, &'static str) {
    match ext {
        "png" => ("png", "image/png"),
        "jpg" => ("jpg", "image/jpeg"),
        "webp" => ("webp", "image/webp"),
        _ => ("mp4", "video/mp4"),
    }
}

/// What a reference file is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Image,
    Video,
    Audio,
}

impl RefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RefKind::Image => "image",
            RefKind::Video => "video",
            RefKind::Audio => "audio",
        }
    }
}

/// Lower-case extension -> kind and content type: png, jpg, jpeg, webp (image/png, image/jpeg, image/jpeg, image/webp);
/// mp4, mov, webm (video/mp4, video/quicktime, video/webm); mp3, wav, m4a (audio/mpeg, audio/wav, audio/mp4). Anything else None.
pub fn ref_ext(ext: &str) -> Option<(RefKind, &'static str)> {
    Some(match ext {
        "png" => (RefKind::Image, "image/png"),
        "jpg" | "jpeg" => (RefKind::Image, "image/jpeg"),
        "webp" => (RefKind::Image, "image/webp"),
        "mp4" => (RefKind::Video, "video/mp4"),
        "mov" => (RefKind::Video, "video/quicktime"),
        "webm" => (RefKind::Video, "video/webm"),
        "mp3" => (RefKind::Audio, "audio/mpeg"),
        "wav" => (RefKind::Audio, "audio/wav"),
        "m4a" => (RefKind::Audio, "audio/mp4"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_zero_to_seven() {
        for b in 0..=7u8 {
            assert_eq!(Status::try_from(b).unwrap() as u8, b);
        }
        assert_eq!(Status::try_from(8), Err(8));
        assert_eq!((0..=8).filter(|&b| is_active(b)).collect::<Vec<_>>(), ACTIVE_STATES.to_vec());
    }

    #[test]
    fn hash_hex() {
        let h = Hash128::of(b"abc");
        assert_eq!(h.to_hex().len(), 32);
        assert_eq!(Hash128::from_hex(&h.to_hex()), Some(h));
        assert_eq!(Hash128::from_hex(&"A".repeat(32)), None);
        assert_eq!(Hash128::from_hex("../x"), None);
    }

    #[test]
    fn media_kinds() {
        assert_eq!(
            (MediaKind::Poster.dir(), MediaKind::Poster.ext()),
            ("poster", "webp")
        );
        assert_eq!(
            (MediaKind::Preview.dir(), MediaKind::Preview.ext()),
            ("preview", "mp4")
        );
        assert_eq!(MediaKind::parse("proxy"), Some(MediaKind::Proxy));
        assert_eq!(MediaKind::parse("etc"), None);
    }

    #[test]
    fn reference_extensions() {
        assert_eq!(ref_ext("jpeg"), Some((RefKind::Image, "image/jpeg")));
        assert_eq!(ref_ext("m4a"), Some((RefKind::Audio, "audio/mp4")));
        assert_eq!(ref_ext("mov").map(|k| k.0.as_str()), Some("video"));
        assert_eq!(ref_ext("PNG"), None);
        assert_eq!(ref_ext("gif"), None);
    }

    #[test]
    fn a_hash_built_in_pieces_equals_the_whole() {
        let mut h = Hash128Hasher::new();
        h.update(b"hel");
        h.update(b"");
        h.update(b"lo world");
        assert_eq!(h.finish(), Hash128::of(b"hello world"));
    }
}

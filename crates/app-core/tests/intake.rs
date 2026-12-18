mod common;

use common::{core, png};
use takes_core::types::{Hash128, MediaKind};

fn webp_bytes() -> Vec<u8> {
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255])));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::WebP).unwrap();
    out
}

#[test]
fn an_image_gets_its_size_and_a_thumbnail_once() {
    let (dir, core) = core();
    let p = dir.path().join("Hero Shot.PNG");
    std::fs::write(&p, png(1600, 800)).unwrap();
    let f = core.ref_add_path(&p, 5).unwrap();
    assert_eq!(
        (f.kind.as_str(), f.ext.as_str(), f.width, f.height, f.name.as_str()),
        ("image", "png", 1600, 800, "Hero Shot.PNG")
    );
    let thumb = Hash128::from_hex(f.thumb.as_deref().unwrap()).unwrap();
    let t = image::open(core.store.path(MediaKind::Poster, thumb)).unwrap();
    assert_eq!((t.width(), t.height()), (384, 192));
    assert!(core.store.ref_path(Hash128::from_hex(&f.hash).unwrap(), "png").is_file());
    // The same content again is the same entry, and keeps the first name.
    let again = core.ref_add_bytes("again.png", &png(1600, 800), 6).unwrap();
    assert_eq!((again.id, again.name.as_str()), (f.id, "Hero Shot.PNG"));
}

#[test]
fn a_small_image_keeps_its_size_in_the_thumbnail() {
    let (_dir, core) = core();
    let f = core.ref_add_bytes("small.png", &png(100, 50), 1).unwrap();
    let thumb = Hash128::from_hex(f.thumb.as_deref().unwrap()).unwrap();
    let t = image::open(core.store.path(MediaKind::Poster, thumb)).unwrap();
    assert_eq!((t.width(), t.height()), (100, 50));
}

#[test]
fn files_that_are_not_what_they_claim_are_refused_in_words() {
    let (dir, core) = core();
    let w = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    let unsupported = "That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio.";
    assert_eq!(core.ref_add_path(&w("notes.txt", b"hello"), 1).unwrap_err(), unsupported);
    assert_eq!(core.ref_add_path(&w("anim.gif", b"GIF89a"), 1).unwrap_err(), unsupported);
    assert_eq!(core.ref_add_path(&w("noext", &png(4, 4)), 1).unwrap_err(), unsupported);
    assert_eq!(
        core.ref_add_path(&w("fake.jpg", b"this is text"), 1).unwrap_err(),
        "That image could not be read. Save it again as PNG or JPG and retry."
    );
    assert_eq!(core.ref_add_path(&w("a.png", b""), 1).unwrap_err(), "That file is empty.");
    assert_eq!(core.ref_add_path(&dir.path().join("a_folder.png"), 1).unwrap_err(), "That file could not be opened.");
    std::fs::create_dir(dir.path().join("dir.png")).unwrap();
    assert_eq!(core.ref_add_path(&dir.path().join("dir.png"), 1).unwrap_err(), "That file could not be opened.");
    assert_eq!(core.ref_add_path(dir.path(), 1).unwrap_err(), "That file could not be opened.");

    // Pasted bytes: typed by their content when the name has no known extension.
    let pasted = core.ref_add_bytes("clipboard", &png(10, 10), 2).unwrap();
    assert_eq!((pasted.kind.as_str(), pasted.ext.as_str(), pasted.name.as_str()), ("image", "png", "clipboard"));
    assert_eq!(core.ref_add_bytes("clipboard", b"plain text", 2).unwrap_err(), unsupported);
    assert_eq!(core.ref_add_bytes("x.png", b"", 2).unwrap_err(), "That file is empty.");

    let good = w("good.png", &png(8, 8));
    let notes = w("notes2.txt", b"x");
    let good2 = w("good2.jpg", &{
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9])))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg)
            .unwrap();
        out
    });
    let paths: Vec<String> = [&good, &notes, &good2].iter().map(|p| p.display().to_string()).collect();
    let results = core.ref_add_paths(&paths, 3);
    assert_eq!(results.len(), 3);
    assert_eq!((results[0].name.as_str(), results[0].file.is_some(), results[0].error.is_none()), ("good.png", true, true));
    assert_eq!((results[1].name.as_str(), results[1].file.is_none()), ("notes2.txt", true));
    assert_eq!(results[1].error.as_deref(), Some(unsupported));
    assert_eq!((results[2].name.as_str(), results[2].file.as_ref().unwrap().ext.as_str()), ("good2.jpg", "jpg"));
}

#[test]
fn a_file_over_the_limit_is_refused_from_its_size_alone() {
    let (dir, core) = core();
    let p = dir.path().join("huge.mp4");
    let f = std::fs::File::create(&p).unwrap();
    f.set_len(takes_app_core::MAX_REF_BYTES + 1).unwrap(); // sparse: never read
    assert_eq!(core.ref_add_path(&p, 1).unwrap_err(), "That file is too large. The limit is 200 MB.");
}

#[test]
fn video_and_audio_wait_for_the_probe() {
    let (_dir, core) = core();
    let f = core.ref_add_bytes("clip.mp4", b"not really a video", 1).unwrap();
    assert_eq!((f.kind.as_str(), f.width, f.height, f.duration_ms, f.thumb.is_none()), ("video", 0, 0, 0, true));
    let a = core.ref_add_bytes("voice.M4A", b"not really audio", 1).unwrap();
    assert_eq!((a.kind.as_str(), a.ext.as_str()), ("audio", "m4a"));

    let probed = core.ref_set_probe(f.id, 720, 1280, 8000, Some(&webp_bytes())).unwrap();
    assert_eq!((probed.width, probed.height, probed.duration_ms), (720, 1280, 8000));
    let thumb = Hash128::from_hex(probed.thumb.as_deref().unwrap()).unwrap();
    assert!(core.store.exists(MediaKind::Poster, thumb));
    assert_eq!(core.ref_files(&[f.id]).unwrap()[0].duration_ms, 8000);

    // A thumbnail that is not a WebP changes nothing.
    for bad in [&b"not webp"[..], &b"RIFF\0\0\0\0WAVE"[..], &b"RIFF"[..]] {
        assert_eq!(core.ref_set_probe(f.id, 1, 2, 3, Some(bad)).unwrap_err(), "That thumbnail could not be used.");
    }
    let mut big = webp_bytes();
    big.resize(512 * 1024 + 1, 0);
    assert_eq!(core.ref_set_probe(f.id, 1, 2, 3, Some(&big)).unwrap_err(), "That thumbnail could not be used.");
    let same = core.ref_files(&[f.id]).unwrap().remove(0);
    assert_eq!((same.width, same.height, same.duration_ms, same.thumb), (720, 1280, 8000, probed.thumb));

    // No thumbnail is fine for audio; an unknown id is an error.
    let au = core.ref_set_probe(a.id, 0, 0, 4200, None).unwrap();
    assert_eq!((au.duration_ms, au.thumb.is_none()), (4200, true));
    assert!(core.ref_set_probe(9999, 1, 1, 1, None).is_err());
}

#[test]
fn the_name_header_is_percent_decoded() {
    use takes_app_core::percent_decode as d;
    assert_eq!(d("Hero%20Shot%20%281%29.png"), "Hero Shot (1).png");
    assert_eq!(d("caf%C3%A9.png"), "caf\u{e9}.png");
    assert_eq!(d("100%.png"), "100%.png");
    assert_eq!(d("bad%zz%"), "bad%zz%");
    assert_eq!(d("%"), "%");
    assert_eq!(d("%\u{e9}x"), "%\u{e9}x");
}

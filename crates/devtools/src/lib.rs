//! Development tools. `seed` fills a database and a media store with a synthetic generation
//! history built from the sample clips, so the app can be measured against about 50,000 videos.

pub mod live;

use std::error::Error;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use takes_client_db::{Db, NewGeneration, NewProject, NewRefFile};
use takes_core::types::{Hash128, MediaKind, RefKind, Resolution, Status};
use takes_media::{thumbhash_of, Store};

pub struct SeedOptions {
    pub items: u32,
    pub seed: u64,
}

#[derive(Debug)]
pub struct SeedReport {
    pub projects: u32,
    pub generations: u32,
    pub posters: u32,
    /// Reference files made from the samples (images and videos).
    pub refs: u32,
}

/// The 15 prompts of `PROMPTS` in `design/mockup.html`.
const PROMPTS: [&str; 15] = [
    "@Image1 sits on the edge of the bed in soft morning light, lifts the bottle from @Image2 toward the camera and smiles. Handheld phone footage with a slight sway.",
    "Close-up of two hands unscrewing a dropper and squeezing three drops into a glass of water. Slow push-in, shallow depth of field, kitchen counter.",
    "@Image1 walks down the hallway talking to the camera, then stops by the window. Natural pace, vertical phone video, no cuts.",
    "The woman from @Image1 rubs her knee, winces, then relaxes into the sofa. Late afternoon living room, locked-off tripod shot.",
    "The bottle from @Image2 turns slowly on a wooden table. Warm side light, soft shadow, dust drifting in the air.",
    "@Image1 laughs with a friend at an outdoor cafe, string lights behind them. The camera drifts left.",
    "Start on the frame. She turns her head to the window and breathes out slowly. Keep the room exactly as it is.",
    "From the start frame to the end frame: she stands up from the sofa and walks to the door in one continuous move.",
    "A doctor in a white coat points at a knee joint model on the desk and nods. Clean clinic office, eye-level medium shot.",
    "A golden retriever trots across the garden toward the camera, ears bouncing. Low angle, slow motion.",
    "Swap the mug in her hand for the bottle in @Image1. Keep her face, the light and the camera move unchanged.",
    "Top-down shot of a breakfast table. A hand places a small bottle next to the plate. Bright and calm, no faces in frame.",
    "@Image1 records a selfie video in a parked car, seatbelt on. She holds up @Image2 and says the line from @Audio1.",
    "Wide shot of a quiet street at dusk. Neon signs flicker and a woman in a long coat walks away from the camera.",
    "Macro of amber liquid swirling into water, lit from behind. Slow and smooth.",
];

const MODES: [&str; 4] = ["refs", "text", "frames", "edit"];

/// Small seeded generator (SplitMix64): the same seed always gives the same sequence.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in 0..1.
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Deserialize)]
struct SampleFile {
    w: u32,
    h: u32,
    duration_ms: u32,
    has_audio: bool,
    proxy: String,
    preview: String,
    posters: Vec<String>,
}

struct Poster {
    hash: Hash128,
    thumbhash: Vec<u8>,
}

struct Sample {
    w: u32,
    h: u32,
    duration_ms: u32,
    has_audio: bool,
    proxy: Hash128,
    preview: Hash128,
    posters: Vec<Poster>,
}

/// The `ref_files` ids of the reference images (each sample's first three posters) and videos (each sample's preview).
struct RefPool {
    images: Vec<i64>,
    videos: Vec<i64>,
}

/// Nearest of the supported aspect ratios to a width and height.
fn aspect_ratio(w: u32, h: u32) -> &'static str {
    const RATIOS: [(&str, f64); 6] =
        [("9:16", 9.0 / 16.0), ("16:9", 16.0 / 9.0), ("1:1", 1.0), ("3:4", 0.75), ("4:3", 4.0 / 3.0), ("21:9", 21.0 / 9.0)];
    let r = (w.max(1) as f64 / h.max(1) as f64).ln();
    RATIOS.iter().min_by(|a, b| (a.1.ln() - r).abs().total_cmp(&(b.1.ln() - r).abs())).map(|x| x.0).unwrap_or("9:16")
}

fn resolution_str(r: Resolution) -> &'static str {
    match r {
        Resolution::P480 => "480p",
        Resolution::P720 => "720p",
        Resolution::P1080 => "1080p",
        // a picture's sizes (the seed makes videos only)
        Resolution::K1 => "1K",
        Resolution::K1_5 => "1.5K",
        Resolution::K2 => "2K",
        Resolution::K4 => "4K",
        // the sizes of the catalogue's other models (the seed makes none of them)
        _ => "720p",
    }
}

fn load_samples(db: &Db, store: &Store, samples_json: &Path, now: i64) -> Result<(Vec<Sample>, RefPool), Box<dyn Error>> {
    let dir = samples_json.parent().unwrap_or_else(|| Path::new("."));
    let files: Vec<SampleFile> = serde_json::from_slice(&std::fs::read(samples_json)?)?;
    if files.is_empty() {
        return Err("samples.json lists no samples".into());
    }
    let mut out = Vec::with_capacity(files.len());
    let mut pool = RefPool { images: Vec::new(), videos: Vec::new() };
    for f in files {
        if f.posters.is_empty() {
            return Err("a sample has no posters".into());
        }
        let mut posters = Vec::with_capacity(f.posters.len());
        for (n, name) in f.posters.iter().enumerate() {
            let path = dir.join(name);
            let hash = store.put_file(MediaKind::Poster, &path)?;
            posters.push(Poster { hash, thumbhash: thumbhash_of(&path)? });
            if n < 3 {
                // The reference image is the poster itself, and its thumbnail is that same poster.
                let bytes = std::fs::read(&path)?;
                let (pw, ph) = image::image_dimensions(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let id = db.upsert_ref_file(&NewRefFile {
                    hash: store.put_ref_bytes(&bytes, "webp")?,
                    kind: RefKind::Image,
                    ext: "webp".into(),
                    name: name.clone(),
                    bytes: bytes.len() as u64,
                    width: pw,
                    height: ph,
                    duration_ms: 0,
                    thumb: Some(hash),
                    created_at: now,
                })?;
                pool.images.push(id);
            }
        }
        let preview_bytes = std::fs::read(dir.join(&f.preview))?;
        pool.videos.push(db.upsert_ref_file(&NewRefFile {
            hash: store.put_ref_bytes(&preview_bytes, "mp4")?,
            kind: RefKind::Video,
            ext: "mp4".into(),
            name: f.preview.clone(),
            bytes: preview_bytes.len() as u64,
            width: f.w,
            height: f.h,
            duration_ms: f.duration_ms,
            thumb: Some(posters[0].hash),
            created_at: now,
        })?);
        out.push(Sample {
            w: f.w,
            h: f.h,
            duration_ms: f.duration_ms,
            has_audio: f.has_audio,
            proxy: store.put_file(MediaKind::Proxy, &dir.join(&f.proxy))?,
            preview: store.put_file(MediaKind::Preview, &dir.join(&f.preview))?,
            posters,
        });
    }
    Ok((out, pool))
}

/// True when every `@Image<n>` / `@Audio<n>` of the prompt resolves in this mode: text and frames rows have no
/// such references, edit rows one image, refs rows two to four images and never audio.
fn prompt_fits(prompt: &str, mode: &str) -> bool {
    let images = match mode {
        "refs" => 2,
        "edit" => 1,
        _ => 0,
    };
    let highest = (1..=9).rev().find(|n| prompt.contains(&format!("@Image{n}"))).unwrap_or(0);
    highest <= images && !prompt.contains("@Audio") && !prompt.contains("@Video")
}

/// The references a generation of this mode carries, picked from the pool.
fn refs_for(mode: &str, prompt: &str, pool: &RefPool, rng: &mut Rng) -> Vec<(String, i64)> {
    fn pick(rng: &mut Rng, ids: &[i64]) -> i64 {
        ids[(rng.next_u64() % ids.len() as u64) as usize]
    }
    match mode {
        "refs" => {
            let count = (2 + (rng.next_u64() % 3) as usize).min(pool.images.len());
            let mut out: Vec<(String, i64)> = Vec::with_capacity(count);
            while out.len() < count {
                let id = pick(rng, &pool.images);
                if !out.iter().any(|(_, o)| *o == id) {
                    out.push(("image".to_string(), id));
                }
            }
            out
        }
        "frames" => {
            let mut out = vec![("start".to_string(), pick(rng, &pool.images))];
            if prompt.contains("end frame") {
                out.push(("end".to_string(), pick(rng, &pool.images)));
            }
            out
        }
        "edit" => vec![("source".to_string(), pick(rng, &pool.videos)), ("image".to_string(), pick(rng, &pool.images))],
        _ => Vec::new(),
    }
}

/// Seeds an empty database, taking "now" from the system clock.
pub fn seed(db: &mut Db, store: &Store, samples_json: &Path, opt: &SeedOptions) -> Result<SeedReport, Box<dyn Error>> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    seed_at(db, store, samples_json, opt, now)
}

/// Like `seed`, with "now" (unix seconds) given, so tests can fix it.
pub fn seed_at(
    db: &mut Db,
    store: &Store,
    samples_json: &Path,
    opt: &SeedOptions,
    now: i64,
) -> Result<SeedReport, Box<dyn Error>> {
    if !db.list_projects(false)?.is_empty() || !db.list_projects(true)?.is_empty() {
        return Err("database is not empty".into());
    }
    let (samples, pool) = load_samples(db, store, samples_json, now)?;
    let posters = samples.iter().map(|s| s.posters.len() as u32).sum();
    let refs = (pool.images.len() + pool.videos.len()) as u32;

    let projects: [(&str, u32, bool); 8] = [
        ("Speed proof", opt.items, false),
        ("Joint drops UGC", 64, false),
        ("Hair serum b-rolls", 48, false),
        ("Sleep gummies hooks", 37, false),
        ("Clinic story", 29, false),
        ("Kitchen demo", 18, false),
        ("Progress proof", 60, false),
        ("Summer sale cutdowns", 41, true),
    ];

    let mut generations = 0;
    for (n, (name, count, archived)) in projects.iter().enumerate() {
        // The first project is the most recently opened.
        let opened_at = now - n as i64 * 3600;
        let project_id = db.insert_project(&NewProject {
            name: (*name).to_string(),
            archived: *archived,
            created_at: opened_at - 86_400,
            opened_at,
        })?;
        let mut rng = Rng(opt.seed ^ (n as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407));
        // References have their own generator so they never move the other picks.
        let mut refs_rng = Rng(opt.seed ^ (n as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let progress_proof = *name == "Progress proof";
        let mut created = now - 9 * 60;
        let mut batch = Vec::with_capacity(5000);
        let mut done_count = 0usize;
        for k in 0..*count as usize {
            if k > 0 {
                if progress_proof {
                    created -= 60;
                } else {
                    let u = rng.unit();
                    created -= ((2.0 + 260.0 * u * u * u) * 60.0).round() as i64;
                }
            }
            let running = if progress_proof { k < 50 } else { n == 0 && k < 2 };
            let failed = !progress_proof && !running && rng.unit() < 0.045;
            let mut g = NewGeneration {
                project_id,
                created_at: created,
                status: Status::Done,
                progress: 100,
                mode: MODES[k % MODES.len()].to_string(),
                prompt: format!("{} #{k}", PROMPTS[k % PROMPTS.len()]),
                params_json: format!("{{\"seed\":{k}}}"),
                width: 0,
                height: 0,
                duration_ms: 0,
                resolution: Resolution::P480,
                has_audio: false,
                downloaded: false,
                error_code: None,
                error_reason: None,
                poster: None,
                preview: None,
                proxy: None,
                thumbhash: None,
                model: "seedance-2.5".to_string(),
                refs: Vec::new(),
            };
            if running {
                g.status = Status::Running;
                g.progress = if progress_proof {
                    ((k * 7) % 100) as u8
                } else if k == 0 {
                    24
                } else {
                    66
                };
            } else if failed {
                g.status = Status::Failed;
                g.progress = 0;
                g.error_code = Some("content_policy".into());
                g.error_reason = Some("real_person".into());
            } else {
                // Done video number i (counted within the project).
                let i = done_count;
                done_count += 1;
                let s = &samples[i % samples.len()];
                let p = &s.posters[(i / samples.len()) % s.posters.len()];
                g.mode = MODES[i % MODES.len()].to_string();
                g.width = s.w;
                g.height = s.h;
                g.duration_ms = s.duration_ms;
                g.has_audio = s.has_audio;
                g.resolution = if rng.unit() < 0.65 { Resolution::P480 } else { Resolution::P720 };
                g.downloaded = rng.unit() < 0.30;
                g.poster = Some(p.hash);
                g.preview = Some(s.preview);
                g.proxy = Some(s.proxy);
                let mut th = p.thumbhash.clone();
                for (b, byte) in th.iter_mut().take(3).enumerate() {
                    *byte = (*byte & !3) | ((i >> (2 * b)) & 3) as u8;
                }
                g.thumbhash = Some(th);
            }
            if progress_proof {
                g.resolution = Resolution::P480;
                g.width = 480;
                g.height = 854;
            }
            // The prompt is the next one in line that only mentions references this mode's row has.
            let start = k % PROMPTS.len();
            let text = (0..PROMPTS.len())
                .map(|d| PROMPTS[(start + d) % PROMPTS.len()])
                .find(|p| prompt_fits(p, &g.mode))
                .expect("some prompt mentions nothing");
            g.prompt = format!("{text} #{k}");
            // Settings follow the sample the row shows (running and failed rows borrow the next one in line).
            let shape = &samples[(if g.status == Status::Done { done_count - 1 } else { k }) % samples.len()];
            let ratio = if g.mode == "frames" || g.mode == "edit" {
                "auto"
            } else if progress_proof {
                "9:16"
            } else {
                aspect_ratio(shape.w, shape.h)
            };
            g.params_json = format!(
                "{{\"v\":1,\"model\":\"seedance-2.5\",\"mode\":\"{}\",\"duration\":{},\"aspect_ratio\":\"{ratio}\",\"resolution\":\"{}\",\"sound\":{}}}",
                g.mode,
                ((shape.duration_ms + 500) / 1000).max(1),
                resolution_str(g.resolution),
                if g.status == Status::Done { g.has_audio } else { shape.has_audio },
            );
            g.refs = refs_for(&g.mode, &g.prompt, &pool, &mut refs_rng);
            batch.push(g);
            generations += 1;
            if batch.len() == 5000 {
                db.insert_generations(&batch)?;
                batch.clear();
            }
        }
        db.insert_generations(&batch)?;
    }
    Ok(SeedReport { projects: projects.len() as u32, generations, posters, refs })
}

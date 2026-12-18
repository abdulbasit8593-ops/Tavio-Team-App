//! `takes-revana-bodies --catalogue <models.json> --image <url> --video <url> --audio <url> [--all]`
//!
//! Prints, as one JSON list, the smallest request the app would send to Revana for every video and picture model of a
//! saved catalogue answer and every way of making of each: `{model, name, maker, kind, way, usable, reason, ways,
//! list_usd, body}`. The bodies are made by the very code the app sends with (`catalogue::map_entry`,
//! `catalogue::sample_jobs`, `revana_body`), so `tools/dev/revana-quote-check.mjs` can ask Revana's free quote
//! whether it would take them. `--all` maps without what earlier quote checks found (every way of every model). It
//! calls nothing and needs no key.

use serde_json::{json, Value};
use takes_providers::catalogue::{map_entry, map_entry_with, rate_for, sample_jobs, SampleFiles};
use takes_providers::revana_body;

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut file, mut image, mut video, mut audio, mut all) = (None, None, None, None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--all" => all = true,
            "--catalogue" => file = args.next(),
            "--image" => image = args.next(),
            "--video" => video = args.next(),
            "--audio" => audio = args.next(),
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let (Some(file), Some(image), Some(video), Some(audio)) = (file, image, video, audio) else {
        eprintln!("usage: takes-revana-bodies --catalogue <models.json> --image <url> --video <url> --audio <url> [--all]");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| {
        eprintln!("the catalogue file cannot be read: {e}");
        std::process::exit(1);
    });
    let catalogue: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        eprintln!("the catalogue file is not JSON: {e}");
        std::process::exit(1);
    });
    let files = SampleFiles { image, video, audio };
    let mut out = Vec::new();
    for entry in catalogue["data"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let mapped = if all { map_entry_with(entry, &Value::Null) } else { map_entry(entry) };
        let Some(m) = mapped else { continue };
        let ways: Vec<String> = m.manifest.modes.iter().map(|d| d.id.clone()).collect();
        let jobs = sample_jobs(&m, &files);
        if jobs.is_empty() {
            out.push(json!({"model": m.id, "name": m.name, "maker": m.maker, "kind": m.kind, "way": Value::Null, "usable": false, "reason": m.unusable, "left_out": m.left_out, "ways": ways}));
        }
        for (way, job) in jobs {
            // what the price table would hold for this request, from the catalogue's own figures
            let text = |id: &str| job.params.get(id).and_then(Value::as_str).unwrap_or("").to_string();
            let sound = job.params.get("sound").and_then(Value::as_bool).unwrap_or(false);
            let has_video = job.refs.iter().any(|r| r.role == "source" || r.role == "video");
            let rate = if has_video { m.price.input.get(&text("resolution")).and_then(Value::as_f64) } else { None }
                .or_else(|| rate_for(&m.price.rates, &text("resolution"), sound, &text("quality"), &text("aspect_ratio")));
            let seconds = job.params.get("duration").and_then(Value::as_f64);
            out.push(json!({
                "model": m.id, "name": m.name, "maker": m.maker, "kind": m.kind, "way": way,
                "usable": m.unusable.is_none(), "reason": m.unusable, "left_out": m.left_out, "ways": ways,
                "unit": m.price.unit, "rate_usd": rate, "seconds": seconds,
                "body": revana_body(&job),
            }));
        }
    }
    println!("{}", serde_json::to_string(&out).unwrap_or_default());
}

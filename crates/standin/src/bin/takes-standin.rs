//! `takes-standin --samples <samples.json> [--api 127.0.0.1:8788] [--files 127.0.0.1:8789] [--job-ms 6000] [--key standin-key] [--catalogue <models.json>]`
//!
//! `--catalogue`: a saved answer of Revana's `GET /v1/models`. The stand-in answers its own `GET /v1/models` with it
//! and makes results for every video and picture model in it. Without it: a small built-in list.

use std::path::PathBuf;

use takes_standin::Options;

fn usage() -> ! {
    eprintln!("usage: takes-standin --samples <samples.json> [--api 127.0.0.1:8788] [--files 127.0.0.1:8789] [--job-ms 6000] [--key standin-key] [--catalogue <models.json>]");
    std::process::exit(2)
}

#[tokio::main]
async fn main() {
    let mut samples_json: Option<PathBuf> = None;
    let mut api = "127.0.0.1:8788".to_string();
    let mut files = "127.0.0.1:8789".to_string();
    let mut job_ms = 6000u64;
    let mut key = "standin-key".to_string();
    let mut catalogue_file: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let Some(v) = args.next() else { usage() };
        match a.as_str() {
            "--samples" => samples_json = Some(PathBuf::from(v)),
            "--api" => api = v,
            "--files" => files = v,
            "--job-ms" => job_ms = v.parse().unwrap_or_else(|_| usage()),
            "--key" => key = v,
            "--catalogue" => catalogue_file = Some(PathBuf::from(v)),
            _ => usage(),
        }
    }
    let Some(samples_json) = samples_json else { usage() };
    let text = std::fs::read_to_string(&samples_json).unwrap_or_else(|e| {
        eprintln!("could not read {}: {e}", samples_json.display());
        std::process::exit(1)
    });
    let list: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        eprintln!("{} is not JSON: {e}", samples_json.display());
        std::process::exit(1)
    });
    let base = samples_json.parent().map(PathBuf::from).unwrap_or_default();
    let samples: Vec<PathBuf> = list
        .as_array()
        .map(|a| a.iter().filter_map(|s| s.get("proxy").and_then(|p| p.as_str())).map(|p| base.join(p)).collect())
        .unwrap_or_default();
    let count = samples.len();
    let parse = |s: &str| s.parse().unwrap_or_else(|_| usage());
    // one line per request, with whether the key came with it (never the key itself)
    takes_standin::log_requests();
    let catalogue = catalogue_file.map(|file| {
        let text = std::fs::read_to_string(&file).unwrap_or_else(|e| {
            eprintln!("could not read {}: {e}", file.display());
            std::process::exit(1)
        });
        serde_json::from_str::<serde_json::Value>(&text).unwrap_or_else(|e| {
            eprintln!("{} is not JSON: {e}", file.display());
            std::process::exit(1)
        })
    });
    let standin = match takes_standin::serve_with(Options { api: parse(&api), files: parse(&files), samples, job_ms, key }, catalogue).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    };
    println!("stand-in provider on {} (files {}), {count} samples", standin.api, standin.files);
    let _ = tokio::signal::ctrl_c().await;
    standin.stop().await;
}

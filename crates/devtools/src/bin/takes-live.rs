//! `takes-live`: the gated first calls to the real providers. Without `--yes` it only prints the plan and spends
//! nothing (no network call is made before the flag is checked). The keys come from `<out>/.env`, never the command line.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use takes_devtools::live::{expected_usd, host_of, plan, price_usd, read_env, scrub, todo, Case, Done};
use takes_providers::{build, FetchMax, Job, JobRef, Poll, Provider, ProviderError, RefUpload};

struct Args {
    provider: String,
    refs: Option<PathBuf>,
    yes: bool,
    resume: bool,
    out: PathBuf,
}

fn parse() -> Result<Args, String> {
    let mut a = Args { provider: "both".into(), refs: None, yes: false, resume: false, out: PathBuf::from("dev-data/live") };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--provider" => a.provider = it.next().ok_or("--provider needs revana, kie or both")?,
            "--refs" => a.refs = Some(PathBuf::from(it.next().ok_or("--refs needs a folder")?)),
            "--out" => a.out = PathBuf::from(it.next().ok_or("--out needs a folder")?),
            "--yes" => a.yes = true,
            "--resume" => a.resume = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if !["revana", "kie", "both"].contains(&a.provider.as_str()) {
        return Err("--provider must be revana, kie or both".into());
    }
    Ok(a)
}

fn images_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.retain(|p| {
        p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.as_str()))
    });
    v.sort();
    v.truncate(3);
    v
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    }
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let env_path = args.out.join(".env");
    let Ok(text) = std::fs::read_to_string(&env_path) else {
        println!("No keys found. Put them in dev-data/live/.env first.");
        std::process::exit(2);
    };
    let env = read_env(&text);
    let mut names: Vec<&str> = Vec::new();
    for (name, key_var) in [("revana", "REVANA_API_KEY"), ("kie", "KIE_API_KEY")] {
        if args.provider != "both" && args.provider != name {
            continue;
        }
        if env.get(key_var).is_none_or(|v| v.is_empty()) {
            println!("{name}: {key_var} is not in the key file, left out.");
        } else if name == "kie" && env.get("KIE_USD_PER_CREDIT").and_then(|v| v.parse::<f64>().ok()).is_none_or(|r| r <= 0.0) {
            println!("kie: KIE_USD_PER_CREDIT is not in the key file, left out.");
        } else {
            names.push(name);
        }
    }
    if names.is_empty() {
        println!("No keys found. Put them in dev-data/live/.env first.");
        std::process::exit(2);
    }
    let images = args.refs.as_deref().map(images_in).unwrap_or_default();
    let cases = plan(&names, &images);
    for c in &cases {
        println!("{} {} 480p 4 s sound off", c.provider, c.id);
    }
    println!("Expected: ${:.2} at list prices", expected_usd(&cases));
    if !args.yes {
        println!("Add --yes to send these paid requests.");
        std::process::exit(2);
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    if let Err(e) = rt.block_on(run(&args, &env, &cases)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn write_json(path: &Path, v: &Value) {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = std::fs::write(path, serde_json::to_vec_pretty(v).unwrap_or_default());
}

async fn run(args: &Args, env: &std::collections::HashMap<String, String>, cases: &[Case]) -> Result<(), String> {
    let out = &args.out;
    let state_path = out.join("state.json");
    let mut state: Vec<Done> = if args.resume {
        std::fs::read_to_string(&state_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut report: Vec<Value> = Vec::new();
    let mut providers: std::collections::HashMap<String, std::sync::Arc<dyn Provider>> = std::collections::HashMap::new();
    for c in cases {
        if providers.contains_key(&c.provider) {
            continue;
        }
        let p = if c.provider == "kie" {
            let rate: f64 = env["KIE_USD_PER_CREDIT"].parse().map_err(|_| "KIE_USD_PER_CREDIT is not a number")?;
            build("kie", "https://api.kie.ai", &env["KIE_API_KEY"], &json!({"usd_per_credit": rate}), false)?
        } else {
            build("revana", "https://api.revana.si", &env["REVANA_API_KEY"], &json!({}), false)?
        };
        let before = p.balance().await.map(|b| json!(b)).unwrap_or(Value::Null);
        println!("{}: balance before {}", c.provider, before);
        report.push(json!({"provider": c.provider, "balance_before": before}));
        providers.insert(c.provider.clone(), p);
    }
    let mut results: Vec<Value> = Vec::new();
    for (case, saved) in todo(cases, &state) {
        let p = providers[&case.provider].clone();
        let started = Instant::now();
        let mut hosts: Vec<String> = Vec::new();
        let fixtures = out.join("fixtures").join(&case.provider);
        let task_id = match saved {
            Some(t) => t,
            None => {
                let mut refs = Vec::new();
                if let Some(img) = &case.image {
                    let bytes = std::fs::metadata(img).map(|m| m.len()).unwrap_or(0);
                    let name = img.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                    let url = match p.upload_reference(&RefUpload { path: img, filename: &name, content_type: content_type(img), bytes }).await {
                        // the provider's address for the file (its expiry does not matter for one run)
                        Ok(u) => u.url,
                        Err(e) => {
                            results.push(verdict(case, &e, started, &hosts));
                            continue;
                        }
                    };
                    hosts.extend(host_of(&url));
                    refs.push(JobRef { role: if case.mode == "frames" { "start" } else { "image" }.into(), url });
                }
                let mut params = serde_json::Map::new();
                params.insert("duration".into(), json!(4));
                params.insert("resolution".into(), json!("480p"));
                params.insert("aspect_ratio".into(), json!("9:16"));
                params.insert("sound".into(), json!(false));
                let model = "seedance-2.5";
                let job = Job {
                    model: model.into(),
                    mode: case.mode.clone(),
                    prompt: case.prompt.clone(),
                    params,
                    refs,
                    max_cost_usd: (case.provider == "revana").then(|| price_usd("revana") * 1.5),
                    spec: serde_json::Value::Null,
                };
                if case.provider == "revana" {
                    match p.estimate(&job).await {
                        Ok(q) => println!("{} {}: free quote ${q:.2}, list ${:.2}", case.provider, case.id, price_usd("revana")),
                        Err(e) => println!("{} {}: no quote ({e})", case.provider, case.id),
                    }
                }
                // one create, never retried
                match p.submit(&job, &format!("takes-live-{}-{}", case.provider, case.id)).await {
                    Ok(t) => {
                        state.push(Done { provider: case.provider.clone(), case_id: case.id.clone(), task_id: t.clone() });
                        write_json(&state_path, &serde_json::to_value(&state).unwrap_or_default());
                        t
                    }
                    Err(e) => {
                        results.push(verdict(case, &e, started, &hosts));
                        continue;
                    }
                }
            }
        };
        // poll every 5 s for a minute, then every 15 s, at most 20 minutes
        let mut last: Option<Poll> = None;
        while started.elapsed() < Duration::from_secs(20 * 60) {
            match p.poll(&task_id).await {
                Ok(poll @ (Poll::Succeeded { .. } | Poll::Failed(_))) => {
                    last = Some(poll);
                    break;
                }
                Ok(_) => {}
                Err(e) => println!("{} {}: poll problem: {e}", case.provider, case.id),
            }
            let wait = if started.elapsed() < Duration::from_secs(60) { 5 } else { 15 };
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
        let secs = started.elapsed().as_secs();
        let entry = match last {
            Some(Poll::Succeeded { files, cost_usd }) => {
                hosts.extend(files.iter().filter_map(|f| host_of(&f.url)));
                write_json(&fixtures.join(format!("{}-poll.json", case.id)), &scrub(&json!({"files": files, "cost_usd": cost_usd})));
                let tmp = out.join(format!("tmp-{}-{}", case.provider, case.id));
                let max = FetchMax { video_bytes: 1 << 30, image_bytes: 50 << 20 };
                match p.fetch_outputs(&task_id, &files, &tmp, &max).await {
                    Ok(got) => {
                        for (f, path) in got {
                            let ext = if path.extension().is_some_and(|e| e == "jpg") { "jpg" } else { "mp4" };
                            let _ = f;
                            let _ = std::fs::rename(&path, out.join(format!("{}-{}.{ext}", case.provider, case.id)));
                        }
                        let _ = std::fs::remove_dir_all(&tmp);
                        json!({"provider": case.provider, "case": case.id, "verdict": "ACCEPTED", "seconds": secs,
                               "charged_usd": cost_usd, "expected_usd": price_usd(&case.provider), "hosts": hosts})
                    }
                    Err(e) => verdict(case, &e, started, &hosts),
                }
            }
            Some(Poll::Failed(f)) => {
                let kind = if f.detail.to_ascii_lowercase().contains("face") { "REFUSED_FACE" } else { "REFUSED_OTHER" };
                write_json(&fixtures.join(format!("{}-poll.json", case.id)), &scrub(&json!({"code": f.code, "reason": f.reason, "detail": f.detail})));
                json!({"provider": case.provider, "case": case.id, "verdict": kind, "failure": f.detail, "seconds": secs,
                       "expected_usd": price_usd(&case.provider), "hosts": hosts})
            }
            _ => json!({"provider": case.provider, "case": case.id, "verdict": "TIMEOUT", "seconds": secs, "hosts": hosts}),
        };
        println!("{} {}: {}", case.provider, case.id, entry["verdict"]);
        results.push(entry);
    }
    for (name, p) in &providers {
        let after = p.balance().await.map(|b| json!(b)).unwrap_or(Value::Null);
        println!("{name}: balance after {after}");
        report.push(json!({"provider": name, "balance_after": after}));
    }
    let all = json!({"cases": results, "balances": report});
    write_json(&out.join("report.json"), &all);
    let mut md = String::from("# takes-live report\n\n| provider | case | verdict | seconds | charged | expected |\n|---|---|---|---|---|---|\n");
    for r in &results {
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            r["provider"].as_str().unwrap_or(""),
            r["case"].as_str().unwrap_or(""),
            r["verdict"].as_str().unwrap_or(""),
            r["seconds"],
            r["charged_usd"],
            r["expected_usd"]
        ));
    }
    let _ = std::fs::write(out.join("report.md"), md);
    println!("Report written to {}", out.join("report.md").display());
    Ok(())
}

fn verdict(case: &Case, e: &ProviderError, started: Instant, hosts: &[String]) -> Value {
    let (kind, words) = match e {
        ProviderError::Refused(f) => (if f.detail.to_ascii_lowercase().contains("face") { "REFUSED_FACE" } else { "REFUSED_OTHER" }, f.detail.clone()),
        other => ("ERROR", other.to_string()),
    };
    json!({"provider": case.provider, "case": case.id, "verdict": kind, "failure": words, "seconds": started.elapsed().as_secs(), "hosts": hosts})
}

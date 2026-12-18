//! The pure parts of `takes-live`: the plan of paid first calls, what they should cost, the key file, the scrub that
//! keeps secrets out of saved answers, and the resume bookkeeping. Nothing here touches the network.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Phase 0's three prompts.
pub const PROMPT_TEXT: &str = "A red ball rolls across a wooden table. Handheld phone video.";
pub const PROMPT_REF: &str = "@Image1 looks into the camera and smiles. Handheld phone video.";
pub const PROMPT_FRAME: &str = "The person looks into the camera and smiles. Handheld phone video.";

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub provider: String,
    pub id: String,
    pub mode: String,
    pub image: Option<PathBuf>,
    pub prompt: String,
}

/// Per provider: the text control, then `ref-<stem>` and `frame-<stem>` per image (at most three images).
pub fn plan(providers: &[&str], images: &[PathBuf]) -> Vec<Case> {
    let mut out = Vec::new();
    for p in providers {
        out.push(Case { provider: p.to_string(), id: "text-control".into(), mode: "text".into(), image: None, prompt: PROMPT_TEXT.into() });
        for img in images.iter().take(3) {
            let stem = img.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
            out.push(Case { provider: p.to_string(), id: format!("ref-{stem}"), mode: "refs".into(), image: Some(img.clone()), prompt: PROMPT_REF.into() });
            out.push(Case { provider: p.to_string(), id: format!("frame-{stem}"), mode: "frames".into(), image: Some(img.clone()), prompt: PROMPT_FRAME.into() });
        }
    }
    out
}

/// The list price of one 4 s, 480p clip.
pub fn price_usd(provider: &str) -> f64 {
    if provider == "kie" { 0.56 } else { 0.36 }
}

/// 4 s at 480p: Revana 0.36, Kie 0.56 each; rounded to cents.
pub fn expected_usd(cases: &[Case]) -> f64 {
    let sum: f64 = cases.iter().map(|c| price_usd(&c.provider)).sum();
    (sum * 100.0).round() / 100.0
}

/// `KEY=value` lines; blank lines and `#` comments are skipped; one pair of quotes around a value is removed.
/// The values are secrets: callers never print them.
pub fn read_env(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))).unwrap_or(v);
            out.insert(k.trim().to_string(), v.to_string());
        }
    }
    out
}

fn secret_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["key", "token", "secret", "authorization", "signature", "upload_headers"].iter().any(|w| k.contains(w))
}

/// Every URL loses its query and fragment; the values of keys named like key, token, secret, authorization,
/// signature and upload_headers become `"<removed>"`.
pub fn scrub(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), if secret_key(k) { Value::String("<removed>".into()) } else { scrub(x) })).collect()),
        Value::Array(a) => Value::Array(a.iter().map(scrub).collect()),
        Value::String(s) if s.starts_with("http://") || s.starts_with("https://") => {
            Value::String(s.split(['?', '#']).next().unwrap_or("").to_string())
        }
        other => other.clone(),
    }
}

/// The host name of an address, nothing else.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let auth = rest.split(['/', '?', '#']).next()?;
    let host = auth.rsplit('@').next()?.split(':').next()?;
    if host.is_empty() { None } else { Some(host.to_string()) }
}

/// A case whose create call was made: `dev-data/live/state.json` lists them, written at once after each create.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub provider: String,
    pub case_id: String,
    pub task_id: String,
}

/// Each case with the task id already saved for it (poll that one; never create it again).
pub fn todo<'a>(cases: &'a [Case], state: &[Done]) -> Vec<(&'a Case, Option<String>)> {
    cases
        .iter()
        .map(|c| (c, state.iter().find(|d| d.provider == c.provider && d.case_id == c.id).map(|d| d.task_id.clone())))
        .collect()
}

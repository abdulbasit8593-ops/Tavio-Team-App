//! `takes submit`: reads a manifest, checks it against the server's models and sends its rows as one batch, through
//! the app that runs on this laptop (`door.rs`): the app puts the rows' files into its own store and sends the rows as
//! its own, so this laptop makes them. They go in parts of 200 rows; the server finds the batch again by name, so the
//! parts land together and a second run sends nothing twice.
//!
//! The manifest is JSON Lines. An optional first line without "key" holds shared defaults (and may name the batch, the
//! project and the model); every other line is one video. A row's own fields win over the defaults:
//!
//! ```text
//! {"batch": "hooks-v1", "model": "seedance-2.5", "duration": 6, "ratio": "9:16"}
//! {"key": "B012-a", "prompt": "A woman opens the jar.", "start": "frames/B012.png"}
//! ```
//!
//! Files ("start", "end", "source", "image"/"images", "video"/"videos", "audio"/"audios", or "refs": [{"role", "path"}])
//! are paths relative to the manifest. "ratio" is the aspect ratio. Every other field is a setting of the model, checked
//! against `takes models <id>`. "note" and "comment" are ignored.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use takes_core::manifest::ModelView;

use crate::creds::Creds;
use crate::door::{AppDoor, DoorError};
use crate::fmt::{one_line, usd};
use crate::Fail;

/// Rows sent in one call.
const CHUNK: usize = 200;
/// Rejected rows shown in the reply (all of them are in the .rejected.tsv file).
const SHOWN: usize = 10;
const ONE_FILE: [&str; 3] = ["start", "end", "source"];
const MANY_FILES: [(&str, &str); 6] = [("image", "image"), ("images", "image"), ("video", "video"), ("videos", "video"), ("audio", "audio"), ("audios", "audio")];
const NOT_SETTINGS: [&str; 11] = ["key", "prompt", "model", "mode", "batch", "project", "refs", "note", "notes", "comment", "comments"];

/// A row the manifest or the server refused, with why.
#[derive(Clone, Debug)]
pub struct Rejected {
    pub key: String,
    pub code: String,
    pub message: String,
}

pub fn rejected(key: &str, code: &str, message: impl Into<String>) -> Rejected {
    Rejected { key: key.to_string(), code: code.to_string(), message: message.into() }
}

/// One video of the manifest.
#[derive(Clone, Debug)]
pub struct Row {
    pub key: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub prompt: String,
    pub params: Map<String, Value>,
    /// (role, file)
    pub refs: Vec<(String, PathBuf)>,
}

pub struct Manifest {
    pub batch: Option<String>,
    pub project: Option<String>,
    pub model: Option<String>,
    pub rows: Vec<Result<Row, Rejected>>,
}

fn text_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn resolve(dir: &Path, p: &str) -> PathBuf {
    let path = Path::new(p.trim());
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    }
}

fn row_of(line: usize, obj: Map<String, Value>, dir: &Path) -> Result<Row, Rejected> {
    let key = text_of(obj.get("key")).ok_or_else(|| rejected(&format!("line{line}"), "bad_key", "\"key\" must be a text such as \"B012-a\"."))?;
    let prompt = match obj.get("prompt") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
        _ => return Err(rejected(&key, "prompt_empty", "Write a prompt: \"prompt\": \"...\".")),
    };
    let mut refs = Vec::new();
    for role in ONE_FILE {
        match obj.get(role) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) if !p.trim().is_empty() => refs.push((role.to_string(), resolve(dir, p))),
            Some(_) => return Err(rejected(&key, "bad_field", format!("\"{role}\" must be one file path."))),
        }
    }
    for (field, role) in MANY_FILES {
        match obj.get(field) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) if !p.trim().is_empty() => refs.push((role.to_string(), resolve(dir, p))),
            Some(Value::Array(list)) => {
                for item in list {
                    match item {
                        Value::String(p) if !p.trim().is_empty() => refs.push((role.to_string(), resolve(dir, p))),
                        _ => return Err(rejected(&key, "bad_field", format!("\"{field}\" must be a file path or a list of file paths."))),
                    }
                }
            }
            Some(_) => return Err(rejected(&key, "bad_field", format!("\"{field}\" must be a file path or a list of file paths."))),
        }
    }
    match obj.get("refs") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            for item in list {
                let role = item.get("role").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty());
                let path = item.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty());
                match (role, path) {
                    (Some(role), Some(path)) => refs.push((role.to_string(), resolve(dir, path))),
                    _ => return Err(rejected(&key, "bad_field", "Each of \"refs\" needs a \"role\" and a \"path\".")),
                }
            }
        }
        Some(_) => return Err(rejected(&key, "bad_field", "\"refs\" must be a list of {\"role\": ..., \"path\": ...}.")),
    }
    let model = text_of(obj.get("model"));
    let mode = text_of(obj.get("mode"));
    let mut params = Map::new();
    for (k, v) in obj {
        if NOT_SETTINGS.contains(&k.as_str()) || ONE_FILE.contains(&k.as_str()) || MANY_FILES.iter().any(|(f, _)| *f == k) {
            continue;
        }
        let id = match k.as_str() {
            "ratio" | "aspect" => "aspect_ratio".to_string(),
            _ => k,
        };
        params.insert(id, v);
    }
    Ok(Row { key, model, mode, prompt, params, refs })
}

/// The aspect ratio's other names ("ratio", "aspect") put under its own, so that a row's value replaces the defaults'
/// whichever name each of them used.
fn canonical(obj: Map<String, Value>) -> Map<String, Value> {
    obj.into_iter().map(|(k, v)| (setting_id(&k).to_string(), v)).collect()
}

/// A setting's id from the name a person or an agent wrote: `ratio` and `aspect` are the aspect ratio.
pub fn setting_id(name: &str) -> &str {
    match name {
        "ratio" | "aspect" => "aspect_ratio",
        other => other,
    }
}

/// Reads a manifest; a line that is not a JSON object stops everything (nothing is sent), naming the line.
pub fn read(path: &Path) -> Result<Manifest, Fail> {
    let shown = path.display();
    let text = std::fs::read_to_string(path).map_err(|e| Fail(format!("Cannot read the manifest {shown}: {e}")))?;
    let dir = std::path::absolute(path).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let mut header: Option<Map<String, Value>> = None;
    let mut seen = false;
    let mut rows = Vec::new();
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let v: Value = serde_json::from_str(line)
            .map_err(|e| Fail(format!("{shown}: line {} is not JSON ({e}). Each line is one JSON object.", i + 1)))?;
        let Value::Object(obj) = v else {
            return Err(Fail(format!("{shown}: line {} is not a JSON object. Each line is one {{...}}.", i + 1)));
        };
        if !obj.contains_key("key") {
            if !seen {
                header = Some(canonical(obj));
                seen = true;
                continue;
            }
            return Err(Fail(format!("{shown}: line {} has no \"key\". Every row needs its own key; only the first line may hold shared defaults.", i + 1)));
        }
        seen = true;
        let mut merged = header.clone().unwrap_or_default();
        merged.extend(canonical(obj));
        rows.push(row_of(i + 1, merged, &dir));
    }
    if rows.is_empty() {
        return Err(Fail(format!("{shown} has no rows. Each line is one video: {{\"key\": \"B012-a\", \"prompt\": \"...\"}}")));
    }
    let h = header.unwrap_or_default();
    Ok(Manifest { batch: text_of(h.get("batch")), project: text_of(h.get("project")), model: text_of(h.get("model")), rows })
}

/// The settings a model takes on this server (a setting that needs a capability the server lacks is left out).
fn settings_of(m: &ModelView) -> Vec<String> {
    m.manifest.params.iter().filter(|p| p.needs.as_ref().is_none_or(|n| m.caps.contains(n))).map(|p| p.id.clone()).collect()
}

fn shown_setting(id: &str) -> &str {
    if id == "aspect_ratio" {
        "ratio"
    } else {
        id
    }
}

/// Where the rejected rows of `manifest` are written: `<manifest>.rejected.tsv` beside it.
pub fn rejected_path(manifest: &Path) -> PathBuf {
    let stem = manifest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "manifest".into());
    let dir = std::path::absolute(manifest).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    dir.join(format!("{stem}.rejected.tsv"))
}

/// Writes the rejected rows as TSV (key, code, message), or removes an old file when there are none. Returns the path
/// written.
pub fn write_rejected(path: &Path, rows: &[Rejected]) -> Result<Option<PathBuf>, Fail> {
    if rows.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(None);
    }
    let mut text = String::from("key\tcode\tmessage\n");
    for r in rows {
        text.push_str(&format!("{}\t{}\t{}\n", one_line(&r.key), one_line(&r.code), one_line(&r.message)));
    }
    std::fs::write(path, text).map_err(|e| Fail(format!("Cannot write {}: {e}", path.display())))?;
    Ok(Some(path.to_path_buf()))
}

/// The rejected rows of a server answer.
pub fn rejected_of(answer: &Value) -> Vec<Rejected> {
    answer
        .get("rejected")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|r| rejected(r.get("key").and_then(Value::as_str).unwrap_or("?"), r.get("code").and_then(Value::as_str).unwrap_or("error"), crate::fmt::text(r, "message")))
                .collect()
        })
        .unwrap_or_default()
}

/// The reply lines of a batch answer: the summary, then up to ten rejected rows.
pub fn reply(prefix: &str, n: usize, ok: usize, new: usize, est: Option<f64>, rejected: &[Rejected], file: Option<&Path>) -> String {
    let mut line = format!("{prefix} n={n}");
    if let Some(est) = est {
        line.push_str(&format!(" est={}", usd(est)));
    }
    line.push_str(&format!(" ok={ok}"));
    if new != ok {
        line.push_str(&format!(" new={new}"));
    }
    line.push_str(&format!(" rejected={}", rejected.len()));
    if let Some(f) = file {
        line.push_str(&format!(" -> {}", f.display()));
    }
    for r in rejected.iter().take(SHOWN) {
        line.push_str(&format!("\n  {}  {}  {}", one_line(&r.key), r.code, one_line(&r.message)));
    }
    if rejected.len() > SHOWN {
        line.push_str(&format!("\n  ... {} more in the file", rejected.len() - SHOWN));
    }
    line
}

/// What sending a set of rows did.
pub struct Sent {
    /// The batch's short id; none for a dry run of a batch that is not made yet.
    pub batch: Option<String>,
    /// Rows asked for, the refused ones included.
    pub total: usize,
    pub ok: usize,
    pub new: usize,
    /// What the new rows may cost (the server says it to a manager's token only).
    pub est: Option<f64>,
    pub refused: Vec<Rejected>,
}

/// Checks `rows_in` against `models` (the server's list) and hands the rows to the app that runs on this laptop
/// (`door`), which puts their files into its own store once each and sends the rows to the project as the batch
/// `name`, as its own: this laptop makes them, and they are recorded as the work of the person's AI agent. They go in
/// parts of 200 (the server finds the batch again by its name, so the parts land together and a second run sends
/// nothing twice). A row without a model gets `default_model`. With `dry_run` everything is checked and nothing is
/// sent (the files are still put into the app: the server checks a request against the facts of its files).
pub fn send_rows(
    door: &AppDoor,
    project_id: &str,
    name: &str,
    models: &[ModelView],
    default_model: Option<String>,
    rows_in: Vec<Result<Row, Rejected>>,
    dry_run: bool,
) -> Result<Sent, DoorError> {
    // 1. the rows' models and settings
    let mut refused: Vec<Rejected> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let total = rows_in.len();
    for r in rows_in {
        let row = match r {
            Ok(row) => row,
            Err(rej) => {
                refused.push(rej);
                continue;
            }
        };
        let model_id = row.model.clone().or(default_model.clone()).unwrap_or_default();
        let Some(model) = models.iter().find(|m| m.manifest.id == model_id) else {
            refused.push(rejected(&row.key, "no_model", format!("There is no model {model_id} on this server. See: takes models")));
            continue;
        };
        let settings = settings_of(model);
        if let Some(bad) = row.params.keys().find(|k| !settings.contains(k)) {
            let list: Vec<&str> = settings.iter().map(|s| shown_setting(s)).collect();
            refused.push(rejected(&row.key, "bad_field", format!("{} is not a setting of {model_id}. Settings: {}.", shown_setting(bad), list.join(", "))));
            continue;
        }
        rows.push(Row { model: Some(model_id), ..row });
    }

    // 2. the rows as the app takes them: each file by its full path (the app reads it and keeps it in its own store)
    let wire: Vec<Value> = rows
        .iter()
        .map(|row| {
            let refs: Vec<Value> = row.refs.iter().map(|(role, p)| json!({"role": role, "path": std::path::absolute(p).unwrap_or_else(|_| p.clone()).display().to_string()})).collect();
            let mut v = json!({"key": row.key, "model": row.model, "prompt": row.prompt, "params": row.params, "refs": refs});
            if let Some(mode) = &row.mode {
                v["mode"] = json!(mode);
            }
            v
        })
        .collect();

    // 3. sent in parts to the same batch, by the app
    let mut batch: Option<String> = None;
    let (mut ok, mut new) = (0usize, 0usize);
    let mut est: Option<f64> = None;
    for part in wire.chunks(CHUNK) {
        let answer = door.call("generate", json!({"project": project_id, "name": name, "rows": part, "dry_run": dry_run}))?;
        if batch.is_none() {
            batch = answer.get("batch").and_then(Value::as_str).map(str::to_string);
        }
        ok += answer.get("ok").and_then(Value::as_u64).unwrap_or(0) as usize;
        new += answer.get("new").and_then(Value::as_u64).unwrap_or(0) as usize;
        if let Some(e) = answer.get("est_usd").and_then(Value::as_f64) {
            est = Some(est.unwrap_or(0.0) + e);
        }
        refused.extend(rejected_of(&answer));
    }
    Ok(Sent { batch, total, ok, new, est, refused })
}

/// `takes submit -p <project> -f <manifest> [--dry-run] [--name <batch>]`.
pub fn submit(c: &Creds, json_out: bool, project_arg: Option<&str>, file: &Path, dry_run: bool, name_arg: Option<&str>) -> Result<i32, Fail> {
    let manifest = read(file)?;
    let client = c.client();
    let origin = client.origin().to_string();
    // the app makes what is sent: it must be open, and signed in as the same person
    let door = AppDoor::open(c).map_err(|e| e.fail(&origin))?;
    let project_text = project_arg
        .map(str::to_string)
        .or(manifest.project.clone())
        .ok_or_else(|| Fail("Say which project: takes submit -p <project> -f <manifest> (see takes project ls).".into()))?;
    let project = crate::cmd::find_project(&client, &project_text)?;
    let name = name_arg
        .map(str::to_string)
        .or(manifest.batch.clone())
        .unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "manifest".into()));
    let models: Vec<ModelView> =
        serde_json::from_value(client.get(&["v1", "models"], &[]).map_err(|e| e.fail(&origin))?).map_err(|_| Fail("The server's model list cannot be read.".into()))?;
    let default_model = manifest.model.clone().or_else(|| models.first().map(|m| m.manifest.id.clone()));
    let Sent { batch, total, ok, new, est, refused } =
        send_rows(&door, &project.id, &name, &models, default_model, manifest.rows, dry_run).map_err(|e| e.fail(&origin))?;
    let written = write_rejected(&rejected_path(file), &refused)?;
    if json_out {
        let rejected_rows: Vec<Value> = refused.iter().map(|r| json!({"key": r.key, "code": r.code, "message": r.message})).collect();
        let mut v = json!({"batch": batch, "project": project.short, "project_name": project.name, "name": name, "dry_run": dry_run, "n": total, "ok": ok, "new": new,
                           "rejected": rejected_rows, "rejected_file": written.as_ref().map(|p| p.display().to_string())});
        if let Some(e) = est {
            v["est_usd"] = json!(e);
        }
        println!("{v}");
        return Ok(0);
    }
    let prefix = match (&batch, dry_run) {
        (Some(b), false) => b.clone(),
        (Some(b), true) => format!("dry-run {b}"),
        (None, true) => "dry-run (new batch)".to_string(),
        (None, false) => "no batch".to_string(),
    };
    println!("{}", reply(&prefix, total, ok, new, est, &refused, written.as_deref()));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A manifest file `name` with `text` in a fresh folder; returns (folder, path).
    fn manifest(name: &str, text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::Builder::new().prefix("takes manifest ").tempdir().expect("a temp folder");
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("write the manifest");
        (dir, path)
    }

    fn fail_text(r: Result<Manifest, Fail>) -> String {
        match r {
            Ok(_) => panic!("the manifest was read"),
            Err(Fail(line)) => line,
        }
    }

    fn ok_rows(m: &Manifest) -> Vec<&Row> {
        m.rows.iter().map(|r| r.as_ref().unwrap_or_else(|e| panic!("a refused row: {e:?}"))).collect()
    }

    #[test]
    fn json_lines_with_a_header_of_defaults_comments_and_crlf() {
        let text = "\u{feff}# the shot list\r\n// made by hand\r\n\r\n\
            {\"batch\": \"hooks-v1\", \"project\": \"p12\", \"model\": \"seedance-2.5\", \"duration\": 6, \"ratio\": \"9:16\", \"sound\": false}\r\n\
            {\"key\": \"B012-a\", \"prompt\": \"A woman opens the jar.\", \"start\": \"frames/B012.png\"}\r\n\
            \r\n\
            {\"key\": \"B013-a\", \"prompt\": \"Push in.\", \"duration\": 8, \"end\": \"frames/e.png\", \"start\": \"frames/s.png\", \"sound\": true}\r\n";
        let (dir, path) = manifest("shots.jsonl", text);
        let m = read(&path).expect("read");
        assert_eq!((m.batch.as_deref(), m.project.as_deref(), m.model.as_deref()), (Some("hooks-v1"), Some("p12"), Some("seedance-2.5")));
        let rows = ok_rows(&m);
        assert_eq!(rows.len(), 2);
        let base = std::path::absolute(dir.path()).unwrap();
        // the defaults reach every row; "ratio" is the aspect ratio; batch, project and model are not settings
        assert_eq!(rows[0].key, "B012-a");
        assert_eq!(rows[0].prompt, "A woman opens the jar.");
        assert_eq!(rows[0].model.as_deref(), Some("seedance-2.5"));
        assert_eq!(Value::Object(rows[0].params.clone()), json!({"duration": 6, "aspect_ratio": "9:16", "sound": false}));
        assert_eq!(rows[0].refs, [("start".to_string(), base.join("frames/B012.png"))]);
        // a row's own fields win
        assert_eq!(Value::Object(rows[1].params.clone()), json!({"duration": 8, "aspect_ratio": "9:16", "sound": true}));
        assert_eq!(rows[1].refs, [("start".to_string(), base.join("frames/s.png")), ("end".to_string(), base.join("frames/e.png"))]);
    }

    #[test]
    fn every_way_of_naming_files_and_settings() {
        let abs = std::path::absolute(Path::new("somewhere/else/src.mp4")).unwrap();
        let text = format!(
            "{{\"key\": 14, \"prompt\": \"Numbers are keys too.\", \"images\": [\"refs/a.png\", \"refs/b.png\"], \"note\": \"x\", \"notes\": \"x\", \"comment\": \"x\", \"comments\": \"x\"}}\n\
             {{\"key\": \"B015\", \"prompt\": \"@Image1 @Video1 @Audio1\", \"image\": \"refs/one.png\", \"video\": [\"v.mp4\"], \"audios\": \"a.mp3\", \"aspect\": \"16:9\", \"mode\": \"refs\", \"model\": \"other\"}}\n\
             {{\"key\": \"B016\", \"prompt\": \"Night.\", \"source\": {}, \"refs\": [{{\"role\": \"image\", \"path\": \"refs/c.png\"}}], \"resolution\": \"720p\", \"start\": null}}\n\
             {{\"key\": \"B017\", \"prompt\": \"Text only.\", \"videos\": [], \"audio\": [\"x.wav\", \"y.wav\"]}}\n",
            serde_json::to_string(&abs.display().to_string()).unwrap()
        );
        let (dir, path) = manifest("refs.jsonl", &text);
        let m = read(&path).expect("read");
        assert_eq!((m.batch.clone(), m.project.clone(), m.model.clone()), (None, None, None), "no header");
        let rows = ok_rows(&m);
        let base = std::path::absolute(dir.path()).unwrap();
        let r = |role: &str, p: &str| (role.to_string(), base.join(p));
        assert_eq!(rows[0].key, "14");
        assert_eq!(rows[0].refs, [r("image", "refs/a.png"), r("image", "refs/b.png")]);
        assert!(rows[0].params.is_empty(), "notes and comments are not settings: {:?}", rows[0].params);
        assert_eq!(rows[1].refs, [r("image", "refs/one.png"), r("video", "v.mp4"), r("audio", "a.mp3")]);
        assert_eq!((rows[1].mode.as_deref(), rows[1].model.as_deref()), (Some("refs"), Some("other")));
        assert_eq!(Value::Object(rows[1].params.clone()), json!({"aspect_ratio": "16:9"}));
        // an absolute path is kept; "refs" names roles itself; a null file is no file
        assert_eq!(rows[2].refs, [("source".to_string(), abs.clone()), r("image", "refs/c.png")]);
        assert_eq!(Value::Object(rows[2].params.clone()), json!({"resolution": "720p"}));
        assert_eq!(rows[3].refs, [r("audio", "x.wav"), r("audio", "y.wav")]);
    }

    #[test]
    fn a_rows_own_setting_wins_whatever_it_is_called() {
        // the defaults say "ratio", the rows say "aspect" or "aspect_ratio": the row's value is the one sent
        let text = "{\"ratio\": \"9:16\"}\n\
            {\"key\": \"a\", \"prompt\": \"x\", \"aspect\": \"16:9\"}\n\
            {\"key\": \"b\", \"prompt\": \"x\", \"aspect_ratio\": \"1:1\"}\n\
            {\"key\": \"c\", \"prompt\": \"x\"}\n";
        let (_dir, path) = manifest("ratios.jsonl", text);
        let m = read(&path).expect("read");
        let ratios: Vec<Value> = ok_rows(&m).iter().map(|r| r.params["aspect_ratio"].clone()).collect();
        assert_eq!(ratios, [json!("16:9"), json!("1:1"), json!("9:16")]);
        // and the other way round
        let text = "{\"aspect_ratio\": \"1:1\"}\n{\"key\": \"a\", \"prompt\": \"x\", \"ratio\": \"16:9\"}\n";
        let (_dir, path) = manifest("ratios2.jsonl", text);
        let m = read(&path).expect("read");
        assert_eq!(ok_rows(&m)[0].params["aspect_ratio"], json!("16:9"));
    }

    #[test]
    fn a_line_that_cannot_be_read_stops_everything_and_names_the_line() {
        for (text, line, words) in [
            ("{\"key\": \"a\", \"prompt\": \"x\"}\n# fine\n{\"key\": \"b\", \"prompt\": \n", 3, "is not JSON"),
            ("{\"key\": \"a\", \"prompt\": \"x\"}\n[1, 2]\n", 2, "is not a JSON object"),
            ("\"just text\"\n", 1, "is not a JSON object"),
            ("{\"batch\": \"x\"}\n{\"key\": \"a\", \"prompt\": \"x\"}\n{\"duration\": 6}\n", 3, "has no \"key\""),
            ("{\"duration\": 5}\n{\"duration\": 6}\n", 2, "has no \"key\""),
        ] {
            let (_dir, path) = manifest("bad.jsonl", text);
            let e = fail_text(read(&path));
            assert!(e.contains(&format!("line {line} ")) && e.contains(words), "{text:?}: {e}");
            assert!(e.contains("bad.jsonl") && !e.contains('\n'), "one line naming the file: {e}");
        }
        for text in ["", "\n# only comments\n\n", "{\"batch\": \"x\"}\n"] {
            let (_dir, path) = manifest("empty.jsonl", text);
            let e = fail_text(read(&path));
            assert!(e.contains("has no rows") && e.contains("\"key\""), "{text:?}: {e}");
        }
        let dir = tempfile::tempdir().unwrap();
        let e = fail_text(read(&dir.path().join("missing.jsonl")));
        assert!(e.starts_with("Cannot read the manifest") && e.contains("missing.jsonl"), "{e}");
    }

    #[test]
    fn a_bad_row_is_refused_with_its_key_and_the_others_are_read() {
        let text = "{\"duration\": 5}\n\
            {\"key\": \"ok-1\", \"prompt\": \"x\"}\n\
            {\"key\": null, \"prompt\": \"no key\"}\n\
            {\"key\": \"\", \"prompt\": \"an empty key\"}\n\
            {\"key\": [1], \"prompt\": \"a key that is a list\"}\n\
            {\"key\": \"blank\", \"prompt\": \"   \"}\n\
            {\"key\": \"num\", \"prompt\": 5}\n\
            {\"key\": \"start\", \"prompt\": \"x\", \"start\": 5}\n\
            {\"key\": \"images\", \"prompt\": \"x\", \"images\": [\"a.png\", 3]}\n\
            {\"key\": \"video\", \"prompt\": \"x\", \"video\": {\"path\": \"v.mp4\"}}\n\
            {\"key\": \"refs-item\", \"prompt\": \"x\", \"refs\": [{\"path\": \"a.png\"}]}\n\
            {\"key\": \"refs-shape\", \"prompt\": \"x\", \"refs\": \"a.png\"}\n\
            {\"key\": \"ok-2\", \"prompt\": \"y\"}\n";
        let (_dir, path) = manifest("rows.jsonl", text);
        let m = read(&path).expect("read");
        let got: Vec<(String, String)> = m
            .rows
            .iter()
            .map(|r| match r {
                Ok(row) => (row.key.clone(), "ok".to_string()),
                Err(rej) => (rej.key.clone(), rej.code.clone()),
            })
            .collect();
        let want: Vec<(String, String)> = [
            ("ok-1", "ok"),
            ("line3", "bad_key"),
            ("line4", "bad_key"),
            ("line5", "bad_key"),
            ("blank", "prompt_empty"),
            ("num", "prompt_empty"),
            ("start", "bad_field"),
            ("images", "bad_field"),
            ("video", "bad_field"),
            ("refs-item", "bad_field"),
            ("refs-shape", "bad_field"),
            ("ok-2", "ok"),
        ]
        .iter()
        .map(|(k, c)| (k.to_string(), c.to_string()))
        .collect();
        assert_eq!(got, want);
        for r in m.rows.iter().filter_map(|r| r.as_ref().err()) {
            assert!(!r.message.is_empty() && !r.message.contains('\n'), "{r:?}");
        }
    }

    #[test]
    fn rejected_rows_go_to_a_tsv_beside_the_manifest() {
        let dir = tempfile::Builder::new().prefix("takes rejected ").tempdir().unwrap();
        let manifest_path = dir.path().join("shots.v2.jsonl");
        let tsv = rejected_path(&manifest_path);
        assert_eq!(tsv, std::path::absolute(dir.path().join("shots.v2.rejected.tsv")).unwrap());
        assert_eq!(rejected_path(&dir.path().join("plain")).file_name().unwrap(), "plain.rejected.tsv");
        let rows = vec![
            rejected("B012-a", "file", "frames/B012.png: no such file. Check the path."),
            rejected("B013\t-a", "bad_field", "colour is not a setting.\nSettings: duration"),
        ];
        assert_eq!(write_rejected(&tsv, &rows).unwrap().as_deref(), Some(tsv.as_path()));
        let text = std::fs::read_to_string(&tsv).unwrap();
        assert_eq!(
            text,
            "key\tcode\tmessage\nB012-a\tfile\tframes/B012.png: no such file. Check the path.\nB013 -a\tbad_field\tcolour is not a setting. Settings: duration\n"
        );
        // a run without refusals removes the old file
        assert_eq!(write_rejected(&tsv, &[]).unwrap(), None);
        assert!(!tsv.exists());
        assert_eq!(write_rejected(&tsv, &[]).unwrap(), None, "no file to remove is fine");
    }

    #[test]
    fn the_reply_line_of_a_batch() {
        let none: Vec<Rejected> = Vec::new();
        assert_eq!(reply("b42", 240, 240, 240, None, &none, None), "b42 n=240 ok=240 rejected=0");
        // est only when the server gave one (a manager's token); new only when it differs from ok
        assert_eq!(reply("b42", 240, 240, 0, Some(172.8), &none, None), "b42 n=240 est=$172.80 ok=240 new=0 rejected=0");
        let refused: Vec<Rejected> = (0..12).map(|i| rejected(&format!("k{i}"), "file", format!("missing {i}"))).collect();
        let file = Path::new("D:/x/shots.rejected.tsv");
        let text = reply("dry-run (new batch)", 24, 12, 12, None, &refused, Some(file));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("dry-run (new batch) n=24 ok=12 rejected=12 -> {}", file.display()));
        assert_eq!(lines[1], "  k0  file  missing 0");
        assert_eq!(lines.len(), 1 + 10 + 1, "ten rejected rows, then how many more");
        assert_eq!(lines[11], "  ... 2 more in the file");
        // a server answer's refusals
        let answer = json!({"rejected": [{"key": "a", "code": "over_limit", "message": "You have reached your limit for today. Ask your manager."}, {"code": "x"}]});
        let rows = rejected_of(&answer);
        assert_eq!((rows[0].key.as_str(), rows[0].code.as_str()), ("a", "over_limit"));
        assert_eq!((rows[1].key.as_str(), rows[1].code.as_str(), rows[1].message.as_str()), ("?", "x", ""));
        assert!(rejected_of(&json!({})).is_empty());
    }
}

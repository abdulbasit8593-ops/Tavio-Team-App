#![allow(dead_code)]
use takes_client_db::{NewGeneration, NewProject};
use takes_core::types::{Resolution, Status};

pub fn project(name: &str) -> NewProject {
    NewProject { name: name.to_string(), archived: false, created_at: 1, opened_at: 1 }
}

pub fn generation(project_id: i64, created_at: i64, prompt: &str) -> NewGeneration {
    NewGeneration {
        project_id,
        created_at,
        status: Status::Done,
        progress: 100,
        mode: "video".to_string(),
        prompt: prompt.to_string(),
        params_json: "{}".to_string(),
        width: 720,
        height: 1280,
        duration_ms: 10_000,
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
        refs: vec![],
    }
}

use takes_client_db::{NewRefFile, NewRequest};
use takes_core::types::{Hash128, RefKind};

/// A reference file whose hash is `[n; 16]` and whose name is `f<n>.<ext>`.
pub fn ref_file(n: u8, kind: RefKind, ext: &str) -> NewRefFile {
    NewRefFile {
        hash: Hash128([n; 16]),
        kind,
        ext: ext.to_string(),
        name: format!("f{n}.{ext}"),
        bytes: 1000,
        width: 0,
        height: 0,
        duration_ms: 0,
        thumb: None,
        created_at: 1,
    }
}

pub fn request(project_id: i64, created_at: i64, key: &str, refs: Vec<(String, i64)>) -> NewRequest {
    NewRequest {
        project_id,
        created_at,
        model: "seedance-2.5".to_string(),
        mode: "video".to_string(),
        prompt: "a prompt".to_string(),
        params_json: "{}".to_string(),
        width: 720,
        height: 1280,
        duration_ms: 5000,
        resolution: Resolution::P480,
        has_audio: true,
        client_key: key.to_string(),
        refs,
    }
}

use base64::Engine;
use takes_core::wire::{GenerationView, ProjectView, RefView};

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn project_view(id: &str, name: &str, seq: i64) -> ProjectView {
    ProjectView { access: String::new(), joined: 0, shared_with: 0, id: id.to_string(), name: name.to_string(), archived: false, created_at: 50, seq, created_by: String::new(), owner_name: String::new() }
}

/// A queued view of server generation `id` in server project `project`, made by `client_key`, at `seq`.
pub fn gen_view(id: &str, client_key: &str, project: &str, seq: i64) -> GenerationView {
    GenerationView { made_by: String::new(), made_by_name: String::new(),
        id: id.to_string(),
        short_id: id.chars().take(6).collect(),
        client_key: client_key.to_string(),
        project_id: project.to_string(),
        created_at: 100,
        state: 0,
        progress: 0,
        model: "seedance-2.5".to_string(),
        mode: "video".to_string(),
        prompt: "a prompt".to_string(),
        params: serde_json::Map::new(),
        width: 720,
        height: 1280,
        duration_ms: 5000,
        resolution: 0,
        has_audio: false,
        error_code: None,
        error_reason: None,
        poster: None,
        preview: None,
        proxy: None,
        thumbhash: None,
        refs: vec![],
        seq,
        archived: false,
    }
}

/// A reference as the server describes it: hash `[n; 16]`, thumbnail `thumb` as the server encodes it.
pub fn ref_view(n: u8, role: &str, ord: u32, name: &str, thumb: Option<String>) -> RefView {
    RefView {
        role: role.to_string(),
        ord,
        hash: Hash128([n; 16]).to_hex(),
        ext: "png".to_string(),
        kind: "image".to_string(),
        name: name.to_string(),
        bytes: 1000,
        width: 640,
        height: 480,
        duration_ms: 0,
        thumb,
    }
}

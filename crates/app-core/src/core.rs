//! The app's shared state: the database pool, the media store and the settings. Commands run on it off the IPC thread.

use std::path::PathBuf;
use std::sync::atomic::AtomicI64;
use std::sync::Arc;

use takes_client_db::{DbPool, Filter, ProjectCard, Row};
use takes_media::Store;

use crate::config::Config;
use crate::remote::Remote;

/// Read-only connections next to the single writer.
pub const READERS: usize = 2;

pub struct Core {
    pub db: DbPool,
    pub store: Arc<Store>,
    pub config: Config,
    pub downloads: PathBuf,
    /// The app name from the package info; downloads go to `<downloads>/<app name>/...`.
    pub app_name: String,
    /// The team server of the signed-in account; None in local mode.
    pub remote: Option<Arc<dyn Remote>>,
    /// The project the editor has open (set by `project_open`); 0 = none.
    pub open_project: AtomicI64,
    /// This app's device id (`Host`: random, kept in `settings.json`); empty in local mode. The server says which
    /// device the full file of a take is on, and the app compares.
    pub device: String,
}

impl Core {
    /// Creates the database, media and downloads folders, then opens the pool and the store.
    pub fn open(config: Config, default_downloads: PathBuf, app_name: &str) -> Result<Core, String> {
        let downloads = config.downloads.clone().unwrap_or(default_downloads);
        if let Some(parent) = config.db.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir_all(&config.media).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
        let db = DbPool::open(&config.db, READERS).map_err(|e| e.to_string())?;
        let store = Arc::new(Store::open(&config.media).map_err(|e| e.to_string())?);
        Ok(Core {
            db,
            store,
            config,
            downloads,
            app_name: app_name.to_string(),
            remote: None,
            open_project: AtomicI64::new(0),
            device: String::new(),
        })
    }

    pub fn list_projects(&self, archived: bool) -> Result<Vec<ProjectCard>, String> {
        self.db.read(|db| db.list_projects(archived)).map_err(|e| e.to_string())
    }

    pub fn tile_index(&self, project_id: i64, filter: &Filter) -> Result<Vec<u8>, String> {
        self.db.read(|db| db.tile_index(project_id, filter)).map_err(|e| e.to_string())
    }

    pub fn tiles_for(&self, project_id: i64, filter: &Filter, ids: &[i64]) -> Result<Vec<u8>, String> {
        self.db.read(|db| db.tiles_for(project_id, filter, ids)).map_err(|e| e.to_string())
    }

    /// The rows, each with whether its own file on this laptop is still where it was saved.
    pub fn rows(&self, ids: &[i64]) -> Result<Vec<Row>, String> {
        let mut rows = self.db.read(|db| db.rows(ids)).map_err(|e| e.to_string())?;
        for row in &mut rows {
            if row.own_file.is_some() {
                row.file_gone = !row.download_path.as_deref().is_some_and(|p| std::path::Path::new(p).is_file());
            } else if row.file_where.as_deref() == Some("laptop") && !self.device.is_empty() && row.file_device.as_deref() == Some(self.device.as_str()) {
                // the server says the file is on this very laptop, but this app has no file of it (it was not found
                // where the app saves its takes): moved or deleted
                row.file_gone = true;
            }
            // a reference's full file is on the laptop it was added on: say which ones are here
            for used in &mut row.refs {
                let f = &mut used.file;
                f.here = takes_core::types::Hash128::from_hex(&f.hash).is_some_and(|h| self.store.ref_path(h, &f.ext).is_file());
            }
        }
        Ok(rows)
    }

    /// Bench mode only: moves the project's running videos on by `step` percent (wrapping at 100); their ids.
    pub fn bench_tick(&self, project_id: i64, step: u8) -> Result<Vec<i64>, String> {
        self.config.bench_only("bench_tick")?;
        self.db.write(|db| db.bump_running(project_id, step)).map_err(|e| e.to_string())
    }

    /// Bench mode only: a new finished video arrives in the project at `now` (a copy of its newest finished video); its id.
    pub fn bench_arrive(&self, project_id: i64, now: i64) -> Result<i64, String> {
        self.config.bench_only("bench_arrive")?;
        self.db.write(|db| db.bench_arrive(project_id, now)).map_err(|e| e.to_string())
    }

    /// Bench mode only: deletes the videos `bench_arrive` made.
    pub fn bench_remove(&self, ids: &[i64]) -> Result<(), String> {
        self.config.bench_only("bench_remove")?;
        self.db.write(|db| db.bench_remove(ids)).map_err(|e| e.to_string())
    }
}

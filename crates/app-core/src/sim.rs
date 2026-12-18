//! The development simulator (`--simulate`): moves the videos Generate created from queued to done or failed,
//! using finished videos already in the database as the results. Seeded history is never touched.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use takes_client_db::{GenPatch, Media};
use takes_core::types::Status;

use crate::core::Core;

/// Time between two steps when the app runs the simulator.
pub const SIM_TICK_MS: u64 = 400;

/// How many distinct sample videos are cached.
const SAMPLES: usize = 64;

/// The videos of one project that changed in a step; `ids` ascending.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub project_id: i64,
    pub ids: Vec<i64>,
    /// True when the web view should read the project's history again instead of refreshing only `ids`.
    #[serde(default)]
    pub resync: bool,
}

#[derive(Default)]
pub struct Simulator {
    samples: Vec<Media>,
}

impl Simulator {
    pub fn new() -> Simulator {
        Simulator::default()
    }

    /// Looked up once there is at least one (an empty database is asked again next step).
    fn load_samples(&mut self, core: &Core) -> Result<(), String> {
        if self.samples.is_empty() {
            self.samples = core.db.read(|db| db.sample_media(SAMPLES)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The sample whose ratio is nearest to `w / h`; the first on a tie.
    fn nearest(&self, w: u32, h: u32) -> Option<&Media> {
        let ratio = |w: u32, h: u32| f64::from(w) / f64::from(h.max(1));
        let want = ratio(w, h);
        let mut best: Option<(&Media, f64)> = None;
        for m in &self.samples {
            let d = (ratio(m.width, m.height) - want).abs();
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((m, d));
            }
        }
        best.map(|(m, _)| m)
    }

    /// One step over every active video made by Generate.
    pub fn step(&mut self, core: &Core, now: i64) -> Result<Vec<Change>, String> {
        let active = core.db.read(|db| db.local_active()).map_err(|e| e.to_string())?;
        if active.is_empty() {
            return Ok(Vec::new());
        }
        self.load_samples(core)?;
        let mut changes: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for g in active {
            if g.status == Status::Queued as u8 {
                if now - g.created_at < 1 {
                    continue;
                }
                // Taking it from queued to running stands in for the server taking the request: its outbox entry is sent.
                core.db.write(|db| db.start_generation(g.id, 1, now)).map_err(|e| e.to_string())?;
                changes.entry(g.project_id).or_default().push(g.id);
                continue;
            }
            let progress = (u32::from(g.progress) + 4 + (g.id % 5) as u32).min(100) as u8;
            let failed = |code: &str, reason: &str| GenPatch {
                status: Some(Status::Failed),
                progress: Some(progress),
                error: Some((code.into(), reason.into())),
                ..GenPatch::default()
            };
            let patch = if g.prompt.contains("#fail") && progress >= 40 {
                failed("content_policy", "real_person")
            } else if g.prompt.contains("#timeout") && progress >= 90 {
                failed("timeout", "timeout")
            } else if progress >= 100 {
                match self.nearest(g.width, g.height) {
                    Some(m) => GenPatch {
                        status: Some(Status::Done),
                        progress: Some(100),
                        media: Some(Media { has_audio: m.has_audio && g.has_audio, ..m.clone() }),
                        ..GenPatch::default()
                    },
                    None => failed("sim_no_media", "no sample media"),
                }
            } else {
                GenPatch { progress: Some(progress), ..GenPatch::default() }
            };
            core.db.write(|db| db.update_generation(g.id, &patch)).map_err(|e| e.to_string())?;
            changes.entry(g.project_id).or_default().push(g.id);
        }
        Ok(changes
            .into_iter()
            .map(|(project_id, mut ids)| {
                ids.sort_unstable();
                Change { project_id, ids, resync: false }
            })
            .collect())
    }
}

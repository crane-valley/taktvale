//! Branching expeditions share a depot and a world clock. Each departure is
//! a regular placed mission, so party hosts need no campaign-specific turns.
pub mod outline;
mod progress;
mod route;
pub mod sample;
mod source;
#[cfg(test)]
mod tests;
pub use progress::{MAX_PROGRESS, Progress};
pub use route::{Leg, Rehearsal};
pub use source::{MAX_PROJECT_BYTES, PROJECT_VERSION, ProjectError};

use super::{
    Deployment, Journal, MAX_BYTES, Mission, Result, Stage, Supplies,
    world::{WorldJournal, WorldSave},
};
use crate::{
    space3::{Position, WorldAnchor, WorldTick},
    wilds,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const MAX_CHAPTERS: usize = 8;
pub const MAX_MANIFEST: usize = 16384;
pub const VERSION: u8 = 1;
pub const PROVISIONED: u8 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outpost {
    pub tip: String,
    pub storehouse: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub region: [i32; 3],
    pub local: [u32; 3],
}
impl Anchor {
    fn checked(&self) -> Result<WorldAnchor> {
        Position::from_parts(self.region, self.local)
            .map(WorldAnchor::new)
            .map_err(|_| "invalid_anchor")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub anchor: Anchor,
    pub travel_ticks: u32,
    pub fare: Supplies,
    pub pack: Supplies,
    pub bounty: Supplies,
    pub next: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub version: u8,
    pub title: String,
    pub first_tick: String,
    pub depot: Supplies,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outpost: Option<Outpost>,
    pub chapters: Vec<Chapter>,
}

fn named<T: serde::de::DeserializeOwned + Serialize>(
    data: &[u8],
    limit: usize,
    error: &'static str,
) -> Result<T> {
    if data.len() > limit {
        return Err("input_limit");
    }
    let value: T = serde_json::from_slice(data).map_err(|_| error)?;
    if serde_json::from_slice::<Value>(data).map_err(|_| error)? != json!(&value) {
        return Err(error);
    }
    Ok(value)
}

fn title(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)
}

fn fingerprint(domain: &[u8], value: impl Serialize) -> String {
    let mut hash = Sha256::new();
    hash.update(domain);
    hash.update(serde_json::to_vec(&value).unwrap());
    format!("{:x}", hash.finalize())
}

impl Definition {
    fn tick(&self) -> Result<u64> {
        let tick = self
            .first_tick
            .parse::<u64>()
            .map_err(|_| "invalid_world_tick")?;
        if tick.to_string() != self.first_tick {
            return Err("invalid_world_tick");
        }
        Ok(tick)
    }
}

pub struct Manifest(Definition);
impl Manifest {
    pub fn read(data: &[u8]) -> Result<Self> {
        Self::checked(named(data, MAX_MANIFEST, "invalid_campaign")?)
    }

    /// Build a manifest from typed input. File and product readers share the
    /// same route, clock, placement and resource checks.
    pub fn checked(m: Definition) -> Result<Self> {
        let valid_version = match &m.outpost {
            None => m.version == VERSION,
            Some(home) => {
                m.version == PROVISIONED
                    && home.tip.len() == 64
                    && home
                        .tip
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9'|b'a'..=b'f'))
                    && home.storehouse != 0
                    && m.depot != Supplies::default()
            }
        };
        if !valid_version
            || !title(&m.title)
            || !m.depot.fits()
            || !(1..=MAX_CHAPTERS).contains(&m.chapters.len())
        {
            return Err("campaign_limit");
        }
        m.tick()?;
        let mut ids = BTreeSet::new();
        let mut reached = BTreeSet::from([m.chapters[0].id.as_str()]);
        for (i, c) in m.chapters.iter().enumerate() {
            if !(1..=24).contains(&c.id.len())
                || !c
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(&c.id)
            {
                return Err("chapter_id");
            }
            if !reached.contains(c.id.as_str()) {
                return Err("chapter_unreachable");
            }
            if !title(&c.title)
                || !c.pack.fits()
                || !c.fare.fits()
                || !c.bounty.fits()
                || (i == 0 && c.travel_ticks != 0)
            {
                return Err("chapter_limit");
            }
            c.anchor.checked()?;
            let mut choices = BTreeSet::new();
            for next in &c.next {
                if !choices.insert(next) || !m.chapters[i + 1..].iter().any(|n| &n.id == next) {
                    return Err("chapter_edge");
                }
                reached.insert(next);
            }
        }
        if serde_json::to_vec(&m).unwrap().len() > MAX_MANIFEST {
            return Err("input_limit");
        }
        Ok(Self(m))
    }
    pub fn files(&self) -> impl Iterator<Item = String> + '_ {
        self.0
            .chapters
            .iter()
            .map(|c| format!("mission-{}.json", c.id))
    }

    /// Consume one ordinary mission per chapter, in manifest order.
    pub fn bind(self, templates: Vec<Mission>) -> Result<Book> {
        let manifest = self.0;
        if templates.len() != manifest.chapters.len() {
            return Err("campaign_sources");
        }
        let first = manifest.tick()?;
        let mut work = 0;
        let mut newest = vec![first; templates.len()];
        for (i, (c, m)) in manifest.chapters.iter().zip(&templates).enumerate() {
            if m.format != 1 || m.deployment.is_some() {
                return Err("expected_template");
            }
            let mut validated = m.clone();
            validated.prepare()?;
            if validated != *m {
                return Err("noncanonical_mission");
            }
            work += u64::from(m.ticks) * 36 * u64::from(m.land.herd);
            if work > wilds::MAX_WORK {
                return Err("campaign_work_limit");
            }
            let end = newest[i]
                .checked_add(u64::from(c.travel_ticks) + u64::from(m.ticks))
                .ok_or("world_tick_overflow")?;
            for next in &c.next {
                let j = manifest
                    .chapters
                    .iter()
                    .position(|n| &n.id == next)
                    .unwrap();
                newest[j] = newest[j].max(end);
            }
            // Reserve the complete placement and replay budget even on a
            // branch the default party will never choose.
            let test = deployed(m, c, "0".repeat(64))?;
            WorldJournal::new(
                Journal::new(test)?,
                c.anchor.checked()?,
                WorldTick(newest[i]),
            )?;
        }
        let id = fingerprint(b"taktvale-emberford-campaign-v1\0", (&manifest, &templates));
        Ok(Book {
            manifest,
            templates,
            first,
            id,
        })
    }
}

fn deployed(template: &Mission, chapter: &Chapter, dispatch: String) -> Result<Mission> {
    let mut m = template.clone();
    m.format = 2;
    m.deployment = Some(Deployment {
        dispatch,
        supplies: chapter.pack,
    });
    if serde_json::to_vec(&m).unwrap().len() > MAX_BYTES {
        return Err("input_limit");
    }
    Ok(m)
}

pub struct Book {
    manifest: Definition,
    templates: Vec<Mission>,
    first: u64,
    id: String,
}

impl Book {
    pub(crate) fn provision(mut self, home: Outpost) -> Result<Self> {
        if self.manifest.outpost.is_some() {
            return Err("already_provisioned");
        }
        self.manifest.version = PROVISIONED;
        self.manifest.outpost = Some(home);
        Manifest::checked(self.manifest)?.bind(self.templates)
    }

    pub fn definition(&self) -> &Definition {
        &self.manifest
    }
    pub fn templates(&self) -> &[Mission] {
        &self.templates
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    fn chapter(&self, id: &str) -> Result<usize> {
        self.manifest
            .chapters
            .iter()
            .position(|c| c.id == id)
            .ok_or("unknown_chapter")
    }
}

//! Portable authoring input. Only the manifest assigns file names and play order.
use super::*;
use std::collections::BTreeMap;

pub const PROJECT_VERSION: u8 = 1;
// Each compact entry adds a 24-byte ID and the enclosing field names.
pub const MAX_PROJECT_BYTES: usize = MAX_MANIFEST + MAX_CHAPTERS * (MAX_BYTES + 64) + 128;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    chapter: String,
    mission: Mission,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u8,
    campaign: Definition,
    missions: Vec<Source>,
}

#[derive(Debug)]
pub struct ProjectError {
    pub code: &'static str,
    pub field: String,
}

impl ProjectError {
    pub(super) fn at(code: &'static str, field: impl Into<String>) -> Self {
        Self {
            code,
            field: field.into(),
        }
    }
}
impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)?;
        if !self.field.is_empty() {
            write!(f, " at {}", self.field)?;
        }
        Ok(())
    }
}
impl std::error::Error for ProjectError {}

impl Book {
    pub fn read_project(data: &[u8]) -> std::result::Result<Self, ProjectError> {
        let project: Project = named(data, MAX_PROJECT_BYTES, "invalid_campaign_project")
            .map_err(|code| ProjectError::at(code, ""))?;
        if project.version != PROJECT_VERSION {
            return Err(ProjectError::at("campaign_project_version", "/version"));
        }
        let manifest = Manifest::read(&serde_json::to_vec(&project.campaign).unwrap())
            .map_err(|code| ProjectError::at(code, "/campaign"))?;
        if project.missions.len() != manifest.0.chapters.len() {
            return Err(ProjectError::at("campaign_sources", "/missions"));
        }
        let mut sources = BTreeMap::new();
        for (i, src) in project.missions.into_iter().enumerate() {
            if !manifest.0.chapters.iter().any(|c| c.id == src.chapter)
                || sources.insert(src.chapter, (i, src.mission)).is_some()
            {
                return Err(ProjectError::at(
                    "campaign_sources",
                    format!("/missions/{i}/chapter"),
                ));
            }
        }
        let mut templates = Vec::with_capacity(sources.len());
        for c in &manifest.0.chapters {
            let (i, raw) = sources
                .remove(&c.id)
                .ok_or_else(|| ProjectError::at("campaign_sources", "/missions"))?;
            let issue = |code| ProjectError::at(code, format!("/missions/{i}/mission"));
            if raw.format != 1 || raw.deployment.is_some() {
                return Err(issue("expected_template"));
            }
            templates.push(Mission::read(&serde_json::to_vec(&raw).unwrap()).map_err(issue)?);
        }
        manifest
            .bind(templates)
            .map_err(|code| ProjectError::at(code, ""))
    }

    pub fn project(&self) -> Value {
        let entries: Vec<_> = self
            .manifest
            .chapters
            .iter()
            .zip(&self.templates)
            .map(|(chapter, mission)| json!({"chapter":chapter.id, "mission":mission}))
            .collect();
        json!({"version":PROJECT_VERSION, "campaign":self.manifest, "missions":entries})
    }

    /// Publish the manifest last so an interrupted import has no playable index.
    pub fn project_files(&self) -> impl Iterator<Item = (String, Vec<u8>)> + '_ {
        let missions = self
            .manifest
            .chapters
            .iter()
            .zip(&self.templates)
            .map(|(c, mission)| {
                (
                    format!("mission-{}.json", c.id),
                    document(mission, MAX_BYTES),
                )
            });
        missions.chain(std::iter::once_with(|| {
            (
                "campaign.json".into(),
                document(&self.manifest, MAX_MANIFEST),
            )
        }))
    }
}

fn document(value: &impl Serialize, limit: usize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).unwrap();
    bytes.push(b'\n');
    if bytes.len() > limit {
        return serde_json::to_vec(value).unwrap();
    }
    bytes
}

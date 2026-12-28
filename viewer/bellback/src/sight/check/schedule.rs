use crate::{Session, shot_boundary};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use taktvale_bellback::landmarks::Landmark;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    version: u8,
    pub shots: Vec<Rule>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    pub id: String,
    #[serde(default = "anchor")]
    pub offsets: Vec<i32>,
    pub subjects: Vec<Target>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    pub id: String,
    pub min_clear: u8,
}

fn anchor() -> Vec<i32> {
    vec![0]
}

impl Request {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let request: Self = serde_json::from_slice(data)?;
        ensure!(request.version == 1, "Expected sight check version 1");
        ensure!(
            (1..=16).contains(&request.shots.len()),
            "Check 1 to 16 shots"
        );
        let mut ids = BTreeSet::new();
        let mut count = 0;
        for rule in &request.shots {
            let name = &rule.id;
            ensure!(
                Landmark::valid_id(name) && ids.insert(name),
                "Invalid or repeated shot {name}"
            );
            ensure!(
                rule.offsets.len() <= 5
                    && rule.offsets.contains(&0)
                    && rule.offsets.windows(2).all(|w| w[0] < w[1])
                    && rule.offsets.iter().all(|v| v.unsigned_abs() <= 300),
                "Use 1 to 5 increasing offsets in -300..=300 including zero for {name}"
            );
            count += rule.offsets.len();
            ensure!(
                (1..=8).contains(&rule.subjects.len()),
                "Use 1 to 8 subjects for {name}"
            );
            let mut seen = BTreeSet::new();
            for target in &rule.subjects {
                let id = target.id.as_str();
                ensure!(
                    seen.insert(id)
                        && (matches!(id, "guardian" | "p1" | "p2" | "p3" | "p4")
                            || id.strip_prefix("mark:").is_some_and(Landmark::valid_id)),
                    "Invalid or repeated subject {id} for {name}"
                );
                ensure!(
                    (1..=crate::sight::POINTS as u8).contains(&target.min_clear),
                    "min_clear must be 1 to 5 for {name}/{id}"
                );
            }
        }
        ensure!(count <= 48, "Check at most 48 frames");
        Ok(request)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Visit {
    pub at: u32,
    pub offset: i32,
    pub rule: usize,
}

impl Rule {
    pub fn schedule(
        &self,
        game: &Session,
        rule: usize,
        visits: &mut Vec<Visit>,
    ) -> Result<usize, &'static str> {
        let (index, shot) = game
            .scene
            .shots
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == self.id)
            .ok_or("unknown_shot")?;
        let marks = &game.take.marks;
        let t = shot_boundary(&game.take, &game.scene, shot)?;
        let bound = |d| {
            t.checked_add_signed(d)
                .filter(|&v| marks.visible(v))
                .ok_or("outside_window")
        };
        let start = bound(self.offsets[0])?;
        let end = bound(*self.offsets.last().unwrap())?;
        if marks.entry.is_some_and(|v| start < v && v <= end)
            || marks.last.is_some_and(|v| start <= v && v < end)
        {
            return Err("crosses_transition");
        }
        for &offset in &self.offsets {
            visits.push(Visit {
                at: t.checked_add_signed(offset).unwrap(),
                offset,
                rule,
            });
        }
        Ok(index)
    }
}

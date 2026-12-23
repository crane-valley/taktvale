//! Resolve authoring names to the existing move slots and sampled weapons.
use super::{Book, Built, MAX_CHAPTERS, Mission, ProjectError, Stop};
use crate::{
    frontier,
    hunt::{self, MAX_CYCLE, MAX_MOVES, MAX_SHIFTS, Pattern, PhasePlan, Shift, Weapon},
    space3::METRE,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Encounter {
    pub(super) id: String,
    pub(super) base: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    approach: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pace: Option<i64>,
    moves: Vec<Attack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phases: Option<Rotation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    light: Option<Blade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heavy: Option<Blade>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attack {
    id: String,
    kind: Pattern,
    #[serde(skip_serializing_if = "Option::is_none")]
    windup: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    active: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reach_cm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius_cm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    damage: Option<u16>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rotation {
    opening: Vec<String>,
    shifts: Vec<Transition>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transition {
    at_hp: u32,
    cycle: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blade {
    #[serde(skip_serializing_if = "Option::is_none")]
    windup: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cost: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    damage: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius_cm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path_cm: Option<Vec<[i64; 4]>>,
}

fn error(field: &str, code: &'static str) -> ProjectError {
    ProjectError::at(code, field.to_owned())
}

fn bounded<T: Ord>(v: T, min: T, max: T, field: &str) -> Built<T> {
    if v < min || v > max {
        return Err(error(field, "encounter_range"));
    }
    Ok(v)
}

// All callers bound the input to [-400, 1200] cm before rounding.
fn units(cm: i64) -> i64 {
    (cm * METRE + cm.signum() * 50) / 100
}

impl Blade {
    fn apply(&self, weapon: &mut Weapon, prefix: &str) -> Built<()> {
        let field = |key: &str| format!("{prefix}/{key}");
        if let Some(v) = self.windup {
            weapon.windup = bounded(v, 1, 180, &field("windup"))?;
        }
        if let Some(v) = self.recovery {
            weapon.recovery = bounded(v, 1, 180, &field("recovery"))?;
        }
        if let Some(v) = self.cost {
            weapon.cost = bounded(v, 1, 100, &field("cost"))?;
        }
        if let Some(v) = self.damage {
            weapon.damage = bounded(v, 1, 100, &field("damage"))?;
        }
        if let Some(v) = self.radius_cm {
            weapon.radius = units(bounded(v, 1, 200, &field("radius_cm"))?);
        }
        if let Some(rows) = &self.path_cm {
            bounded(rows.len(), 1, hunt::MAX_PATH, &field("path_cm"))?;
            let mut last = 0_i64;
            let mut path = Vec::with_capacity(rows.len());
            for (j, &[window, x, y, z]) in rows.iter().enumerate() {
                let component = |k| format!("{prefix}/path_cm/{j}/{k}");
                last = bounded(window, last.max(1), (last + 1).min(8), &component(0))?;
                path.push([
                    last,
                    units(bounded(x, -400, 400, &component(1))?),
                    units(bounded(y, 0, 600, &component(2))?),
                    units(bounded(z, 0, 600, &component(3))?),
                ]);
            }
            weapon.path = path;
        }
        Ok(())
    }
}

impl Attack {
    fn compile(&self, base: &[hunt::Move], prefix: &str) -> Built<hunt::Move> {
        let field = |key: &str| format!("{prefix}/{key}");
        let mut m = base
            .iter()
            .find(|m| m.kind == self.kind)
            .copied()
            .ok_or_else(|| error(&field("kind"), "unknown_attack"))?;
        if let Some(v) = self.windup {
            m.windup = bounded(v, 1, 600, &field("windup"))?;
        }
        if let Some(v) = self.active {
            m.active = bounded(v, 2, 120, &field("active"))?;
        }
        if let Some(v) = self.recovery {
            m.recovery = bounded(v, 1, 600, &field("recovery"))?;
        }
        if let Some(v) = self.reach_cm {
            m.reach = units(bounded(v, 1, 1200, &field("reach_cm"))?);
        }
        if let Some(v) = self.radius_cm {
            m.radius = units(bounded(v, 1, 300, &field("radius_cm"))?);
        }
        if let Some(v) = self.damage {
            m.damage = bounded(v, 1, 100, &field("damage"))?;
        }
        Ok(m)
    }
}

pub(super) fn check(entries: &[Encounter], chapters: &[Stop], catalog: &Book) -> Built<()> {
    bounded(entries.len(), 0, MAX_CHAPTERS, "/encounters")?;
    let mut names = BTreeSet::new();
    for (i, e) in entries.iter().enumerate() {
        let at = |key: &str| format!("/encounters/{i}/{key}");
        if !frontier::named(&e.id) || !names.insert(&e.id) || catalog.chapter(&e.id).is_ok() {
            return Err(error(&at("id"), "invalid_encounter_id"));
        }
        if catalog.chapter(&e.base).is_err() {
            return Err(error(&at("base"), "unknown_encounter"));
        }
    }
    for (i, c) in chapters.iter().enumerate() {
        if let Some(id) = &c.encounter {
            if !names.contains(id) && catalog.chapter(id).is_err() {
                return Err(error(
                    &format!("/chapters/{i}/encounter"),
                    "unknown_encounter",
                ));
            }
            if names.contains(id) && c.shift.is_some() {
                return Err(error(
                    &format!("/chapters/{i}/shift"),
                    "use_encounter_phases",
                ));
            }
        }
    }
    if let Some(i) = entries
        .iter()
        .position(|e| !chapters.iter().any(|c| c.encounter.as_ref() == Some(&e.id)))
    {
        return Err(error(&format!("/encounters/{i}/id"), "unused_encounter"));
    }
    Ok(())
}

impl Encounter {
    pub(super) fn labels(&self) -> Vec<String> {
        self.moves.iter().map(|m| m.id.clone()).collect()
    }

    fn cycle(&self, ids: &[String], at: &str, used: &mut [bool]) -> Built<Vec<u8>> {
        bounded(ids.len(), 1, MAX_CYCLE, at)?;
        ids.iter()
            .enumerate()
            .map(|(i, name)| {
                let slot = self
                    .moves
                    .iter()
                    .position(|m| m.id == *name)
                    .ok_or_else(|| error(&format!("{at}/{i}"), "unknown_attack"))?;
                used[slot] = true;
                Ok(slot as u8)
            })
            .collect()
    }

    pub(super) fn install(&self, index: usize, mission: &mut Mission) -> Built<()> {
        let at = |key: &str| format!("/encounters/{index}/{key}");
        let boss = &mut mission.boss;
        if let Some(v) = self.approach {
            boss.approach = bounded(v, 1, 600, &at("approach"))?;
        }
        if let Some(v) = self.pace {
            boss.pace = bounded(v, 0, 384, &at("pace"))?;
        }
        bounded(self.moves.len(), 1, MAX_MOVES, &at("moves"))?;
        let mut ids = BTreeSet::new();
        let mut compiled = Vec::with_capacity(self.moves.len());
        for (j, attack) in self.moves.iter().enumerate() {
            let path = at(&format!("moves/{j}"));
            if !frontier::named(&attack.id) || !ids.insert(&attack.id) {
                return Err(error(&format!("{path}/id"), "invalid_attack_id"));
            }
            compiled.push(attack.compile(&boss.moves, &path)?);
        }
        boss.moves = compiled;
        if let Some(plan) = &self.phases {
            bounded(plan.shifts.len(), 1, MAX_SHIFTS, &at("phases/shifts"))?;
            let mut used = vec![false; self.moves.len()];
            let opening = self.cycle(&plan.opening, &at("phases/opening"), &mut used)?;
            let mut shifts = Vec::new();
            let mut previous = boss.health;
            for (j, shift) in plan.shifts.iter().enumerate() {
                let path = at(&format!("phases/shifts/{j}"));
                if !(1..previous).contains(&shift.at_hp) {
                    return Err(error(&format!("{path}/at_hp"), "phase_threshold"));
                }
                previous = shift.at_hp;
                let cycle = self.cycle(&shift.cycle, &format!("{path}/cycle"), &mut used)?;
                shifts.push(Shift {
                    at_hp: shift.at_hp,
                    cycle,
                });
            }
            if let Some(j) = used.iter().position(|b| !*b) {
                return Err(error(&at(&format!("moves/{j}/id")), "unused_attack"));
            }
            boss.phases = Some(PhasePlan { opening, shifts });
            mission.rules = 3;
        } else {
            boss.phases = None;
            mission.rules = 2;
        }
        if let Some(setting) = &self.light {
            setting.apply(&mut mission.weapons.light, &at("light"))?;
        }
        if let Some(setting) = &self.heavy {
            setting.apply(&mut mission.weapons.heavy, &at("heavy"))?;
        }
        Ok(())
    }
}

pub(super) fn schema(id: &Value, preset: &Value) -> Value {
    let integer = |lo: i64, hi: i64| json!({"type":"integer","minimum":lo,"maximum":hi});
    let move_spec = json!({"type":"object","additionalProperties":false,
        "required":["id","kind"],"properties":{
        "id":id,"kind":{"enum":["sweep","crash","ripple"]},
        "windup":integer(1,600),"active":integer(2,120),"recovery":integer(1,600),
        "reach_cm":integer(1,1200),"radius_cm":integer(1,300),"damage":integer(1,100)
    }});
    let blade = json!({"type":"object","additionalProperties":false,"properties":{
        "windup":integer(1,180),"recovery":integer(1,180),"damage":integer(1,100),
        "radius_cm":integer(1,200),"cost":integer(1,100),"path_cm":{"type":"array",
            "minItems":1,"maxItems":hunt::MAX_PATH,
            "items":{"type":"array","minItems":4,"maxItems":4,"items":integer(-400,600),
            "description":"[hit window 1..8, side -400..400, up 0..600, forward 0..600] in centimetres. Start at window 1. Hold or advance by one."}}
    }});
    let cycle = json!({"type":"array","minItems":1,"maxItems":MAX_CYCLE,"items":id});
    let phases = json!({"type":"object","additionalProperties":false,"required":["opening","shifts"],
        "properties":{"opening":cycle,"shifts":{"type":"array","minItems":1,"maxItems":MAX_SHIFTS,
        "items":{"type":"object","required":["at_hp","cycle"],"additionalProperties":false,
            "properties":{"at_hp":integer(1,999999),"cycle":cycle}}}}});
    json!({"type":"array","maxItems":MAX_CHAPTERS,"items":{
        "type":"object","required":["id","base","moves"],"additionalProperties":false,
        "properties":{"id":id,"base":preset,"approach":integer(1,600),"pace":integer(0,384),
        "moves":{"type":"array","minItems":1,"maxItems":MAX_MOVES,"items":move_spec},
        "light":blade,"heavy":blade,"phases":phases}
    }})
}

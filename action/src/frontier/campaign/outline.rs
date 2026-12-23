//! Small authoring requests expand into ordinary, self-contained campaign projects.
use super::*;
use crate::hunt::{MAX_CYCLE, Pattern, PhasePlan, Shift};

#[cfg(test)]
mod tests;
mod valley;

pub const SAMPLE: &[u8] = include_bytes!("../../../examples/saltwind-watch.json");
pub const REEDGLASS: &[u8] = include_bytes!("../../../examples/reedglass.json");
pub const MAX_OUTLINE: usize = 16_384;
const OUTLINE_VERSION: u8 = 1;
type Built<T> = std::result::Result<T, ProjectError>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    at_hp: u32,
    cycle: Vec<Pattern>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    id: String,
    title: String,
    map: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    valley: Option<String>,
    next: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<[i32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seed: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encounter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    health: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shift: Option<Change>,
    #[serde(skip_serializing_if = "Option::is_none")]
    travel_ticks: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fare: Option<Supplies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pack: Option<Supplies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bounty: Option<Supplies>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Outline {
    version: u8,
    catalog: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_tick: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depot: Option<Supplies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    valleys: Option<Vec<valley::Valley>>,
    chapters: Vec<Stop>,
}

fn catalog() -> Result<Book> {
    Manifest::read(sample::MANIFEST)?.bind(sample::templates()?)
}

impl Stop {
    fn expand(
        self,
        base: &Book,
        i: usize,
        valleys: &[valley::Valley],
    ) -> Built<(Chapter, Mission)> {
        let err = |code, field: &str| ProjectError::at(code, format!("/chapters/{i}/{field}"));
        let map = base
            .chapter(&self.map)
            .map_err(|_| err("unknown_map", "map"))?;
        let foe = base
            .chapter(self.encounter.as_ref().unwrap_or(&self.map))
            .map_err(|_| err("unknown_encounter", "encounter"))?;
        let placement = &base.manifest.chapters[map].anchor;
        let mut mission = base.templates[map].clone();
        if let Some(seed) = self.seed {
            mission.land.seed = seed;
        }
        if let Some(id) = self.valley {
            let (j, layout) = valleys
                .iter()
                .enumerate()
                .find(|(_, v)| v.id == id)
                .ok_or_else(|| err("unknown_valley", "valley"))?;
            layout.place(&mut mission, j)?;
        }
        let battle = &base.templates[foe];
        mission.ticks = mission.ticks.max(battle.ticks);
        mission.boss.clone_from(&battle.boss);
        mission.weapons.clone_from(&battle.weapons);
        mission.rules = battle.rules;
        if let Some(health) = self.health {
            if !(1..=1_000_000).contains(&health) {
                return Err(err("invalid_health", "health"));
            }
            mission.boss.health = health;
        }
        if let Some(shift) = self.shift {
            if !(1..mission.boss.health).contains(&shift.at_hp) {
                return Err(err("phase_threshold", "shift/at_hp"));
            }
            if !(1..=MAX_CYCLE).contains(&shift.cycle.len()) {
                return Err(err("phase_cycle", "shift/cycle"));
            }
            // Slots differ between encounters. Resolve names after selecting the moves.
            let moves = &mission.boss.moves;
            let cycle = shift
                .cycle
                .iter()
                .enumerate()
                .map(|(j, pattern)| {
                    moves
                        .iter()
                        .position(|m| m.kind == *pattern)
                        .and_then(|slot| u8::try_from(slot).ok())
                        .ok_or_else(|| err("unknown_attack", &format!("shift/cycle/{j}")))
                })
                .collect::<Built<Vec<_>>>()?;
            mission.rules = 3;
            mission.boss.phases = Some(PhasePlan {
                opening: (0..moves.len() as u8).collect(),
                shifts: vec![Shift {
                    at_hp: shift.at_hp,
                    cycle,
                }],
            });
        }
        let chapter = Chapter {
            id: self.id,
            title: self.title,
            next: self.next,
            anchor: Anchor {
                region: self.region.unwrap_or(placement.region),
                local: placement.local,
            },
            travel_ticks: self.travel_ticks.unwrap_or(0),
            fare: self.fare.unwrap_or_default(),
            pack: self.pack.unwrap_or_default(),
            bounty: self.bounty.unwrap_or_default(),
        };
        Ok((chapter, mission))
    }
}

pub fn compose(bytes: &[u8]) -> Built<Book> {
    let draft: Outline = named(bytes, MAX_OUTLINE, "invalid_campaign_outline")
        .map_err(|code| ProjectError::at(code, ""))?;
    if draft.version != OUTLINE_VERSION {
        return Err(ProjectError::at("outline_version", "/version"));
    }
    if !(1..=MAX_CHAPTERS).contains(&draft.chapters.len()) {
        return Err(ProjectError::at("campaign_limit", "/chapters"));
    }
    let base = catalog().map_err(|code| ProjectError::at(code, "/catalog"))?;
    if base.id() != draft.catalog {
        return Err(ProjectError::at("catalog_mismatch", "/catalog"));
    }
    let valleys = draft.valleys.as_deref().unwrap_or_default();
    valley::check(valleys, &draft.chapters)?;
    let mut chapters = Vec::with_capacity(draft.chapters.len());
    let mut templates = Vec::new();
    for (i, stop) in draft.chapters.into_iter().enumerate() {
        let (chapter, mission) = stop.expand(&base, i, valleys)?;
        chapters.push(chapter);
        templates.push(mission);
    }
    Manifest::checked(Definition {
        version: VERSION,
        title: draft.title,
        first_tick: draft.first_tick.unwrap_or_else(|| "0".to_owned()),
        depot: draft.depot.unwrap_or_default(),
        chapters,
    })
    .and_then(|m| m.bind(templates))
    .map_err(|code| {
        ProjectError::at(
            code,
            match code {
                "invalid_world_tick" => "/first_tick",
                "campaign_limit" | "world_tick_overflow" => "",
                _ => "/chapters",
            },
        )
    })
}

pub fn preview(book: &Book) -> Result<Value> {
    let mut report = Progress::new(book).check()?;
    report["title"] = json!(book.definition().title);
    for path in report["paths"].as_array_mut().unwrap() {
        if let Some(id) = path["issue"]["chapter"].as_str() {
            let index = book.chapter(id)?;
            path["issue"]["outline_pointer"] = json!(format!("/chapters/{index}"));
        }
    }
    Ok(report)
}

/// Discovery for both read-only tools and the standalone offline authoring kit.
pub fn schema() -> Value {
    let title = json!({"type":"string","minLength":1,"maxLength":80});
    let id = json!({"type":"string","pattern":"^[a-z0-9-]{1,24}$"});
    let amount = json!({"type":"integer","minimum":0,"maximum":99});
    let u32_field = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let stock = json!({"type":"object","required":["timber","stone","berries"],
        "additionalProperties":false,"properties":{"timber":amount,"stone":amount,"berries":amount}});
    let preset = json!({"type":"string","enum":["spark","ford","quarry","crown"]});
    let shift = json!({"type":"object","additionalProperties":false,
        "required":["at_hp","cycle"],"properties":{
        "at_hp":{"type":"integer","minimum":1,"maximum":999999},
        "cycle":{"type":"array","minItems":1,"maxItems":MAX_CYCLE,
            "items":{"enum":["sweep","crash","ripple"]}}}});
    let chapter = json!({"type":"object","additionalProperties":false,
    "required":["id","title","map","next"],"properties":{
        "id":id,"title":title,"map":preset,"encounter":preset,"valley":id,
        "region":{"type":"array","minItems":3,"maxItems":3,
            "items":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX}},
        "seed":u32_field,"health":{"type":"integer","minimum":1,"maximum":1000000},
        "shift":shift,"travel_ticks":u32_field,"fare":stock,"pack":stock,"bounty":stock,
        "next":{"type":"array","uniqueItems":true,"maxItems":MAX_CHAPTERS-1,"items":id}
    }});
    json!({"type":"object","additionalProperties":false,"required":["version","catalog","title","chapters"],
        "properties":{"version":{"const":OUTLINE_VERSION},"catalog":{"type":"string","pattern":"^[a-f0-9]{64}$"},
        "title":title,"first_tick":{"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$"},
        "depot":stock,"valleys":valley::schema(&id),"chapters":{"type":"array","minItems":1,"maxItems":MAX_CHAPTERS,"items":chapter}}})
}

pub fn guide() -> Result<Value> {
    let base = catalog()?;
    let entries: Vec<_> = base.manifest.chapters.iter().zip(&base.templates).map(|(c,m)| {
        let cycle: Vec<_> = m.boss.moves.iter().map(|a|a.kind).collect();
        json!({"id":c.id,"region":c.anchor.region,"seed":m.land.seed,"chill_ticks":m.chill_ticks,
            "radius":m.land.radius,"herd":m.land.herd,
            "costs":m.costs,"health":m.boss.health,"cycle":cycle,"ticks":m.ticks})
    }).collect();
    let example: Value = serde_json::from_slice(SAMPLE).map_err(|_| "invalid_campaign_outline")?;
    let custom: Value =
        serde_json::from_slice(REEDGLASS).map_err(|_| "invalid_campaign_outline")?;
    if example["catalog"] != base.id() || custom["catalog"] != base.id() {
        return Err("catalog_mismatch");
    }
    Ok(
        json!({"version":OUTLINE_VERSION,"catalog":base.id(),"presets":entries,
        "campaign_outline":example,"valley_outline":custom,"campaign_outline_schema":schema(),"max_outline_bytes":MAX_OUTLINE,
        "max_chapters":MAX_CHAPTERS,"max_cycle":MAX_CYCLE}),
    )
}

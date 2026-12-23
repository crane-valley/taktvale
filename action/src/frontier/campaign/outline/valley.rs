//! Place a shared landscape and turn each traveler's errands into ordinary mission routes.
use super::{Built, MAX_CHAPTERS, Mission, ProjectError, Stop};
use crate::frontier::{
    self, Cell, Costs, Hill, Kind, Land, MAX_HILLS, MAX_PROPS, MAX_SITES, MAX_TASKS, Prop, Site,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Traveler {
    at: Cell,
    via: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Valley {
    pub(super) id: String,
    river_z: i32,
    half_width: u8,
    hills: Vec<Hill>,
    props: Vec<Prop>,
    sites: Vec<Site>,
    party: [Traveler; 4],
    together: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chill_ticks: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    costs: Option<Costs>,
}

fn problem(i: usize, field: &str, code: &'static str) -> ProjectError {
    ProjectError::at(code, format!("/valleys/{i}/{field}"))
}

pub(super) fn check(layouts: &[Valley], chapters: &[Stop]) -> Built<()> {
    if layouts.len() > MAX_CHAPTERS {
        return Err(ProjectError::at("valley_limit", "/valleys"));
    }
    let mut ids = BTreeSet::new();
    for (i, v) in layouts.iter().enumerate() {
        if !frontier::named(&v.id) || !ids.insert(&v.id) {
            return Err(problem(i, "id", "invalid_valley"));
        }
    }
    for (i, stop) in chapters.iter().enumerate() {
        if let Some(id) = &stop.valley
            && !ids.contains(id)
        {
            return Err(ProjectError::at(
                "unknown_valley",
                format!("/chapters/{i}/valley"),
            ));
        }
    }
    if let Some(i) = layouts
        .iter()
        .position(|v| !chapters.iter().any(|c| c.valley.as_ref() == Some(&v.id)))
    {
        return Err(problem(i, "id", "unused_valley"));
    }
    Ok(())
}

fn errand(land: &Land, ids: &[String], i: usize, field: &str) -> Built<()> {
    for (j, name) in ids.iter().enumerate() {
        let at = || format!("{field}/{j}");
        let index = land
            .index(name)
            .ok_or_else(|| problem(i, &at(), "unknown_site"))?;
        if matches!(land.sites[index].kind, Kind::Den | Kind::Beacon) {
            return Err(problem(i, &at(), "automatic_destination"));
        }
    }
    Ok(())
}

impl Valley {
    pub(super) fn place(&self, mission: &mut Mission, i: usize) -> Built<()> {
        let fail = |field: &str, code| problem(i, field, code);
        let land = &mut mission.land;
        land.river_z = self.river_z;
        land.half_width = self.half_width;
        land.hills.clone_from(&self.hills);
        land.props.clone_from(&self.props);
        land.sites.clone_from(&self.sites);
        land.check_fields()
            .map_err(|(code, field)| fail(&field, code))?;
        if let Some(period) = self.chill_ticks {
            if !(15..=600).contains(&period) {
                return Err(fail("chill_ticks", "mission_limit"));
            }
            mission.chill_ticks = period;
        }
        if let Some(costs) = self.costs {
            for (field, price) in [("costs/gear", costs.gear), ("costs/fire", costs.fire)] {
                if price == [0, 0] || price.into_iter().any(|v| v > 99) {
                    return Err(fail(field, "mission_limit"));
                }
            }
            mission.costs = costs;
        }
        if self.together.len() > MAX_TASKS - 2 {
            return Err(fail("together", "route_limit"));
        }
        errand(land, &self.together, i, "together")?;
        // The land checks require exactly one of each. Resolve by role so the
        // creator can rename either endpoint without touching the party.
        let endpoint = |kind| {
            land.sites
                .iter()
                .find(|s| s.kind == kind)
                .unwrap()
                .id
                .clone()
        };
        let den = endpoint(Kind::Den);
        let beacon = endpoint(Kind::Beacon);
        for (seat, traveler) in self.party.iter().enumerate() {
            let at = traveler.at;
            if !land.contains(at) || land.obstacle(frontier::units(at)).is_some() {
                return Err(fail(&format!("party/{seat}/at"), "invalid_spawn"));
            }
            let field = format!("party/{seat}/via");
            if traveler.via.len() + self.together.len() + 2 > MAX_TASKS {
                return Err(fail(&field, "route_limit"));
            }
            errand(land, &traveler.via, i, &field)?;
            mission.spawn[seat] = at;
            let path = &mut mission.routes[seat];
            path.clone_from(&traveler.via);
            path.extend(self.together.iter().cloned());
            path.extend([den.clone(), beacon.clone()]);
        }
        // Controls tied to the preset's clock and location cannot be transplanted.
        mission.controls.clear();
        Ok(())
    }
}

pub(super) fn schema(id: &Value) -> Value {
    let cell = json!({"type":"array","minItems":2,"maxItems":2,"items":{
        "type":"integer","minimum":i32::MIN,"maximum":i32::MAX}});
    let price = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":99}});
    let path = json!({"type":"array","maxItems":MAX_TASKS-2,"items":id});
    let member = json!({"type":"object","additionalProperties":false,"required":["at","via"],
        "properties":{"at":cell,"via":path}});
    let hill = json!({"type":"object","additionalProperties":false,"required":["at","radius","rise_cm"],
        "properties":{"at":cell,"radius":{"type":"integer","minimum":2,"maximum":96},
        "rise_cm":{"type":"integer","minimum":-1500,"maximum":2500}}});
    let prop = json!({"type":"object","additionalProperties":false,"required":["at","kind"],
        "properties":{"at":cell,"kind":{"enum":["pine","maple","boulder","lantern"]}}});
    let site = json!({"type":"object","additionalProperties":false,"required":["id","kind","at"],
        "properties":{"id":id,"at":cell,"kind":{"enum":["timber","stone","berries","forge","hearth","den","beacon","post"]}}});
    let layout = json!({"type":"object","additionalProperties":false,
    "required":["id","river_z","half_width","hills","props","sites","party","together"],
    "properties":{
        "id":id,
        "river_z":{"type":"integer","minimum":-262144,"maximum":262144},
        "half_width":{"type":"integer","minimum":1,"maximum":18},
        "hills":{"type":"array","maxItems":MAX_HILLS,"items":hill},
        "props":{"type":"array","maxItems":MAX_PROPS,"items":prop},
        "sites":{"type":"array","minItems":4,"maxItems":MAX_SITES,"items":site},
        "party":{"type":"array","minItems":4,"maxItems":4,"items":member},
        "together":path,"chill_ticks":{"type":"integer","minimum":15,"maximum":600},
        "costs":{"type":"object","additionalProperties":false,"required":["gear","fire"],
            "properties":{"gear":price,"fire":price}}
    }});
    json!({"type":"array","items":layout,"maxItems":MAX_CHAPTERS})
}

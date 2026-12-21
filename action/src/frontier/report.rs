use super::*;
use serde_json::{Value, json};

impl Game {
    fn remaining(&self) -> Value {
        let camp = self.state.camp;
        let goal = if self.state.stage == Stage::Won {
            "complete"
        } else if !camp.gear {
            "forge_gear"
        } else if !camp.fire {
            "build_hearth"
        } else if self.state.stage == Stage::Encounter && camp.seal {
            "return"
        } else if self.state.stage == Stage::Encounter {
            "defeat"
        } else if camp.seal {
            "deliver"
        } else {
            "assemble"
        };
        let costs = self.mission.costs;
        let missing = |i: usize, have: u8| {
            let need = if camp.gear { 0 } else { costs.gear[i] }
                + if camp.fire { 0 } else { costs.fire[i] };
            need.saturating_sub(have)
        };
        json!({"next":goal,"missing":{"timber":missing(0,camp.timber),"stone":missing(1,camp.stone)},
            "coldest":self.state.team.iter().enumerate().min_by_key(|(_,p)|p.warmth).map(|(i,_)|i)})
    }
    pub fn survey(&self) -> Value {
        let s = &self.state;
        let land = &self.mission.land;
        let views:Vec<_>=s.team.iter().enumerate().map(|(slot,p)|{
            let name=|i:usize|land.sites[i].id.as_str();
            json!({"slot":slot,"at":p.at,"region":wilds::region(p.at),"height_cm":land.elevation(p.at),
                "warmth":p.warmth,"sheltered":self.sheltered(slot),"near":self.nearby(slot).map(name),
                "task":self.next_site(slot).map(name),"waypoint":self.next_point(slot)})
        }).collect();
        let sites: Vec<_> = land
            .sites
            .iter()
            .zip(&s.renew)
            .map(|(v, t)| {
                json!({
                    "id":v.id,"kind":v.kind,"at":units(v.at),"surface":land.surface(v.at),
                    "ready_in":t.saturating_sub(self.wildlife.tick())
                })
            })
            .collect();
        json!({"field_tick":self.wildlife.tick(),"settlement":s.camp,"travelers":views,"sites":sites,"navigation":self.nav_work})
    }
    pub fn report(&self) -> Value {
        let s = &self.state;
        json!({"version":1,"mission":self.mission.digest(),"tick":s.tick,"stage":s.stage,
            "progress":s.progress,"remaining":self.remaining(),"rewards":self.hunt.state().members.map(|m|m.rewards),
            "hp":self.hunt.state().boss.hp,"survey":self.survey(),
            "wildlife":self.wildlife.counts(),"state":self.digest(),"trace":self.trace()})
    }
}

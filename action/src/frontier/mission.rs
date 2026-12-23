use super::*;
use crate::wilds;
pub const SAMPLE: &str = include_str!("../../examples/emberford.json");
pub const MAX_TICKS: u32 = wilds::MAX_STEPS;
pub const MAX_BYTES: usize = 131072;
pub const MAX_SPANS: usize = 1024;
pub const MAX_TASKS: usize = 32;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supplies {
    pub timber: u8,
    pub stone: u8,
    pub berries: u8,
}

impl Supplies {
    pub fn fits(self) -> bool {
        self.timber <= 99 && self.stone <= 99 && self.berries <= 99
    }

    pub fn from_camp(camp: Camp) -> Self {
        Self {
            timber: camp.timber,
            stone: camp.stone,
            berries: camp.berries,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deployment {
    pub dispatch: String,
    pub supplies: Supplies,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mission {
    pub format: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deployment: Option<Deployment>,
    pub rules: u8,
    pub land: Land,
    pub spawn: [Cell; 4],
    pub costs: Costs,
    pub chill_ticks: u32,
    pub boss: hunt::Creature,
    pub weapons: hunt::Weapons,
    pub routes: [Vec<String>; 4],
    pub ticks: u32,
    pub controls: Vec<Span>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Costs {
    pub gear: [u8; 2],
    pub fire: [u8; 2],
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub slot: u8,
    pub tick: u32,
    pub ticks: u32,
    pub input: Input,
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub x: i8,
    pub z: i8,
    pub button: Button,
}
impl Input {
    pub fn valid(self) -> bool {
        (-1..=1).contains(&self.x) && (-1..=1).contains(&self.z)
    }
    pub(super) fn to_fight(self) -> hunt::Command {
        hunt::Command {
            x: self.x,
            z: self.z,
            button: match self.button {
                Button::Light => hunt::Button::Light,
                Button::Heavy => hunt::Button::Heavy,
                Button::Dodge => hunt::Button::Dodge,
                Button::Jump => hunt::Button::Jump,
                _ => hunt::Button::Wait,
            },
        }
    }
    pub(super) fn from_fight(c: hunt::Command) -> Self {
        Self {
            x: c.x,
            z: c.z,
            button: match c.button {
                hunt::Button::Light => Button::Light,
                hunt::Button::Heavy => Button::Heavy,
                hunt::Button::Dodge => Button::Dodge,
                hunt::Button::Jump => Button::Jump,
                hunt::Button::Wait => Button::Wait,
            },
        }
    }
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Wait,
    Use,
    Eat,
    Light,
    Heavy,
    Dodge,
    Jump,
}

impl Mission {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err("input_limit");
        }
        let mut m: Self = serde_json::from_slice(bytes).map_err(|_| "invalid_mission")?;
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "invalid_mission")?;
        if v != serde_json::json!(m) {
            return Err("invalid_mission");
        }
        m.prepare()?;
        Ok(m)
    }
    pub fn digest(&self) -> String {
        format!("{:x}", Sha256::digest(serde_json::to_vec(self).unwrap()))
    }
    pub fn encounter(&self) -> Result<hunt::Hunt> {
        hunt::Hunt::new(hunt::Script {
            format: 1,
            rules: self.rules,
            content: 1,
            ticks: self.ticks,
            repeat: false,
            boss: self.boss.clone(),
            weapons: self.weapons.clone(),
            overrides: vec![],
            offline: vec![],
        })
        .map_err(|e| e.code())
    }
    pub(super) fn prepare(&mut self) -> Result<()> {
        if !matches!(self.rules, 1..=3) {
            return Err("mission_version");
        }
        match (self.format, &self.deployment) {
            (1, None) => {}
            (2, Some(order)) => {
                if !order.supplies.fits()
                    || order.dispatch.len() != 64
                    || !order
                        .dispatch
                        .bytes()
                        .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
                {
                    return Err("invalid_deployment");
                }
            }
            _ => return Err("mission_version"),
        }
        self.land.check()?;
        if !(1..=MAX_TICKS).contains(&self.ticks)
            || !(15..=600).contains(&self.chill_ticks)
            || self.controls.len() > MAX_SPANS
            || self.routes.iter().any(|r| r.len() > MAX_TASKS)
            || ![self.costs.gear, self.costs.fire]
                .iter()
                .all(|p| p != &[0, 0] && p.iter().all(|n| *n <= 99))
        {
            return Err("mission_limit");
        }
        if self
            .spawn
            .iter()
            .any(|&at| !self.land.contains(at) || self.land.obstacle(units(at)).is_some())
        {
            return Err("invalid_spawn");
        }
        if self
            .routes
            .iter()
            .flatten()
            .any(|id| self.land.index(id).is_none())
        {
            return Err("unknown_site");
        }
        if u64::from(self.ticks) * 4 * 9 * u64::from(self.land.herd) > wilds::MAX_WORK {
            return Err("work_limit");
        }
        self.controls.sort_unstable_by_key(|s| (s.tick, s.slot));
        let mut next = [0; 4];
        for s in &self.controls {
            let end = next.get_mut(usize::from(s.slot)).ok_or("invalid_control")?;
            if !s.input.valid()
                || s.tick < *end
                || s.tick >= self.ticks
                || s.ticks == 0
                || s.ticks > self.ticks - s.tick
            {
                return Err("invalid_control");
            }
            *end = s.tick + s.ticks;
        }
        self.encounter()?;
        Ok(())
    }
    pub(super) fn wildlife(&self) -> Result<wilds::World> {
        let ticks = self.ticks;
        wilds::World::new(wilds::Plan {
            version: 1,
            seed: self.land.seed,
            radius: self.land.radius,
            herd: self.land.herd,
            ticks,
            paths: self
                .spawn
                .iter()
                .enumerate()
                .map(|(slot, &at)| wilds::Path {
                    slot: slot as u8,
                    start: units(at),
                    legs: vec![wilds::Leg {
                        ticks,
                        step: [0; 2],
                    }],
                })
                .collect(),
        })
    }
}

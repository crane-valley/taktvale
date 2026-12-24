pub mod audit;
pub mod camp;
pub mod checkpoint;
pub mod crossing;
pub mod frontier;
pub mod hunt;
pub mod playtest;
pub mod project;
pub mod reduce;
pub mod room3;
pub mod session;
pub mod wilds;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{Action, Arena, Command, Error, Id, SLOTS, Side};

pub const MAX_TICKS: u32 = 64;

#[derive(Debug, Serialize)]
pub struct Fault {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    tick: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<Error>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Box<Value>>,
}

impl Fault {
    pub fn input_limit(max_bytes: u64) -> Self {
        Self {
            max_bytes: Some(max_bytes),
            ..Self::new("input_limit")
        }
    }

    pub fn at(code: &'static str, field: &str) -> Self {
        Self {
            field: Some(field.into()),
            ..Self::new(code)
        }
    }

    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            tick: None,
            reason: None,
            field: None,
            location: None,
            max_bytes: None,
            detail: None,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    slot: u8,
    side: Side,
    x: u8,
    y: u8,
    hp: u8,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    tick: u32,
    actor: Id,
    action: Action,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Goal {
    actor: Id,
    hp: u8,
}

#[derive(Clone, Copy, Deserialize, Serialize, Eq, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Content {
    Legacy(u8),
    Tuned { version: u8, enemy: Id, windup: u8 },
}

impl Content {
    pub fn validate(self) -> Result<(), Fault> {
        match self {
            Self::Legacy(1) => Ok(()),
            Self::Tuned {
                version: 2,
                enemy: Id(slot, 1),
                windup,
            } if usize::from(slot) < SLOTS
                && (2..=taktvale_action::MAX_WINDUP).contains(&windup) =>
            {
                Ok(())
            }
            Self::Tuned { version: 2, .. } => Err(Fault::at("invalid_windup", "content")),
            _ => Err(Fault::new("unsupported_version")),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    format: u8,
    rules: u8,
    pub content: Content,
    ticks: u32,
    fighters: Vec<Spawn>,
    commands: Vec<Input>,
    goals: Vec<Goal>,
}

fn change(a: &Value, b: &Value, path: &mut String) -> Value {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            for (k, v) in x {
                if v != &y[k] {
                    path.push('/');
                    path.push_str(k);
                    return change(v, &y[k], path);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                if x.get(i) != y.get(i) {
                    path.push('/');
                    path.push_str(&i.to_string());
                    return change(&a[i], &b[i], path);
                }
            }
        }
        _ => {}
    }
    json!({"path":path,"expected":a,"observed":b})
}
pub fn decode<T: serde::de::DeserializeOwned + Serialize>(
    bytes: &[u8],
    code: &'static str,
) -> Result<T, Fault> {
    let data: T = serde_json::from_slice(bytes).map_err(|err| Fault {
        location: Some((err.line(), err.column())),
        ..Fault::new(code)
    })?;
    // Reject positional structs and missing nullable fields accepted by Serde.
    if serde_json::from_slice::<Value>(bytes).map_err(|_| Fault::new(code))? != json!(&data) {
        return Err(Fault::new(code));
    }
    Ok(data)
}

#[derive(Serialize, Eq, PartialEq)]
pub struct Outcome {
    actor: Id,
    expected: u8,
    observed: u8,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
}

impl Scenario {
    pub fn parse(bytes: &[u8]) -> Result<Self, Fault> {
        let case: Self = decode(bytes, "invalid_scenario")?;
        case.validate()?;
        Ok(case)
    }

    pub fn validate(&self) -> Result<(), Fault> {
        self.initial().map(|_| ())
    }

    fn initial(&self) -> Result<(Arena, Vec<Goal>), Fault> {
        self.content.validate()?;
        if (self.format, self.rules) != (1, 1) {
            return Err(Fault::new("unsupported_version"));
        }
        if !(1..=MAX_TICKS).contains(&self.ticks) {
            return Err(Fault::new("tick_limit"));
        }
        if self.goals.is_empty() || self.goals.len() > SLOTS {
            return Err(Fault::new("invalid_goals"));
        }
        if self.fighters.len() > SLOTS
            || ![Side::Player, Side::Enemy]
                .into_iter()
                .all(|s| self.fighters.iter().any(|f| f.side == s))
        {
            return Err(Fault::new("invalid_roster"));
        }
        if self.commands.len() > MAX_TICKS as usize * SLOTS
            || self.commands.iter().any(|cmd| cmd.tick >= self.ticks)
        {
            return Err(Fault::new("invalid_schedule"));
        }
        if let Content::Tuned { enemy, .. } = self.content
            && !self
                .fighters
                .iter()
                .any(|f| f.slot == enemy.0 && f.side == Side::Enemy)
        {
            return Err(Fault::at("invalid_enemy", "content.enemy"));
        }
        let mut arena = Arena::default();
        for (index, f) in self.fighters.iter().enumerate() {
            let windup = match self.content {
                Content::Tuned { enemy, windup, .. } if f.slot == enemy.0 => windup,
                _ => 1,
            };
            arena
                .spawn_with_windup(f.slot, f.side, f.x, f.y, f.hp, windup)
                .map_err(|reason| Fault {
                    reason: Some(reason),
                    field: Some(format!("fighters[{index}]")),
                    ..Fault::new("invalid_spawn")
                })?;
        }
        let mut goals = self.goals.clone();
        goals.sort_by_key(|g| g.actor);
        if goals.iter().any(|g| arena.hp(g.actor).is_none())
            || goals.windows(2).any(|g| g[0].actor == g[1].actor)
        {
            return Err(Fault::new("invalid_goals"));
        }
        Ok((arena, goals))
    }

    fn simulate(&self) -> Result<(Vec<Outcome>, Vec<taktvale_action::Frame>), Fault> {
        self.simulate_with(None)
    }

    fn simulate_with(
        &self,
        checkpoint: Option<(u32, Arena)>,
    ) -> Result<(Vec<Outcome>, Vec<taktvale_action::Frame>), Fault> {
        let (mut arena, goals) = self.initial()?;
        let mut commands = self.commands.clone();
        commands.sort_by_key(|c| (c.tick, c.actor));
        let mut commands = commands.into_iter().peekable();
        let mut frames = Vec::new();
        for t in 0..=self.ticks {
            // Validate reachability against the prefix before continuing from
            // the decoded state. The terminal boundary must be checked too.
            if let Some((cut, saved)) = checkpoint
                && t == cut
            {
                if saved != arena {
                    return Err(Fault::new("checkpoint_mismatch"));
                }
                arena = saved;
            }
            if t == self.ticks {
                break;
            }
            let mut actions = Vec::new();
            while let Some(c) = commands.next_if(|c| c.tick == t) {
                actions.push(Command {
                    actor: c.actor,
                    action: c.action,
                });
            }
            let frame = arena.step(&actions).map_err(|reason| Fault {
                tick: Some(t),
                reason: Some(reason),
                field: Some("commands".into()),
                ..Fault::new("invalid_command")
            })?;
            frames.push(frame);
        }
        let results = goals
            .into_iter()
            .map(|goal| {
                let observed = arena.hp(goal.actor).unwrap_or(0);
                let passed = observed == goal.hp;
                Outcome {
                    actor: goal.actor,
                    expected: goal.hp,
                    observed,
                    status: if passed { "passed" } else { "failed" },
                    code: (!passed).then_some("hp_mismatch"),
                }
            })
            .collect();
        Ok((results, frames))
    }

    pub fn play(self, inspect: Option<u32>) -> Result<(u8, Value), Fault> {
        if inspect.is_some_and(|t| t >= self.ticks) {
            return Err(Fault {
                tick: inspect,
                ..Fault::new("invalid_tick")
            });
        }
        let (goals, mut frames) = self.simulate()?;
        if let Some(tick) = inspect {
            frames = vec![frames.swap_remove(tick as usize)];
        }
        Ok(self.trace(goals, frames))
    }

    fn trace(&self, goals: Vec<Outcome>, frames: Vec<taktvale_action::Frame>) -> (u8, Value) {
        let passed = goals.iter().all(|g| g.code.is_none());
        (
            if passed { 0 } else { 3 },
            json!({
                "rules": self.rules, "content": self.content, "format": self.format,
                "ticks": self.ticks, "frames": frames, "goals": goals
            }),
        )
    }
}

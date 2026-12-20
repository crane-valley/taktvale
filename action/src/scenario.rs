use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{Action, Arena, Command, Error, Id, SLOTS, Side};

pub const MAX_TICKS: u32 = 64;

#[derive(Debug, Serialize)]
pub struct Fault {
    code: &'static str,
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
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    slot: u8,
    side: Side,
    x: u8,
    y: u8,
    hp: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    tick: u32,
    actor: Id,
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Goal {
    actor: Id,
    hp: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    format: u8,
    rules: u8,
    content: u8,
    ticks: u32,
    fighters: Vec<Spawn>,
    commands: Vec<Input>,
    goals: Vec<Goal>,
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

impl Scenario {
    pub fn parse(bytes: &[u8]) -> Result<Self, Fault> {
        let case: Self = decode(bytes, "invalid_scenario")?;
        if (case.format, case.rules, case.content) != (1, 1, 1) {
            return Err(Fault::new("unsupported_version"));
        }
        if !(1..=MAX_TICKS).contains(&case.ticks) {
            return Err(Fault::new("tick_limit"));
        }
        if case.goals.is_empty() || case.goals.len() > SLOTS {
            return Err(Fault::new("invalid_goals"));
        }
        if case.fighters.len() > SLOTS
            || ![Side::Player, Side::Enemy]
                .into_iter()
                .all(|s| case.fighters.iter().any(|f| f.side == s))
        {
            return Err(Fault::new("invalid_roster"));
        }
        if case.commands.len() > MAX_TICKS as usize * SLOTS
            || case.commands.iter().any(|cmd| cmd.tick >= case.ticks)
        {
            return Err(Fault::new("invalid_schedule"));
        }
        Ok(case)
    }

    pub fn play(mut self, inspect: Option<u32>) -> Result<(u8, Value), Fault> {
        if inspect.is_some_and(|t| t >= self.ticks) {
            return Err(Fault {
                tick: inspect,
                ..Fault::new("invalid_tick")
            });
        }
        let mut arena = Arena::default();
        for (index, f) in self.fighters.into_iter().enumerate() {
            arena
                .spawn(f.slot, f.side, f.x, f.y, f.hp)
                .map_err(|reason| Fault {
                    reason: Some(reason),
                    field: Some(format!("fighters[{index}]")),
                    ..Fault::new("invalid_spawn")
                })?;
        }
        self.goals.sort_by_key(|g| g.actor);
        if self.goals.iter().any(|g| arena.hp(g.actor).is_none())
            || self.goals.windows(2).any(|g| g[0].actor == g[1].actor)
        {
            return Err(Fault::new("invalid_goals"));
        }
        self.commands.sort_by_key(|c| (c.tick, c.actor));
        let mut commands = self.commands.into_iter().peekable();
        let mut frames = Vec::new();
        for t in 0..self.ticks {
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
            if inspect.is_none_or(|tick| tick == t) {
                frames.push(frame)
            }
        }
        let mut goals = Vec::new();
        let mut passed = true;
        for goal in self.goals {
            let actual = arena.hp(goal.actor).unwrap_or(0);
            let mut result = json!({
                "actor": goal.actor, "expected": goal.hp, "observed": actual, "status": "passed"
            });
            if actual != goal.hp {
                passed = false;
                result["status"] = json!("failed");
                result["code"] = json!("hp_mismatch");
            }
            goals.push(result);
        }
        Ok((
            if passed { 0 } else { 3 },
            json!({
                "rules": self.rules, "content": self.content, "format": self.format,
                "ticks": self.ticks, "frames": frames, "goals": goals
            }),
        ))
    }
}

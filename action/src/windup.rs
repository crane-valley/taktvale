//! One append-only Crossfire edit history per explicitly chosen working directory.

use crate::{
    SAMPLE, SCHEMA,
    artifact::{digest, open},
    read_input,
    scenario::{Content, Fault, Scenario, decode},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
};
use taktvale_action::{Id, MAX_WINDUP};

pub const CAPACITY: usize = 64;
pub const MAX_BYTES: u64 = 4096;
const ENEMY: Id = Id(2, 1);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Edit,
    Undo,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    operation: Operation,
    actor: String,
    base: String,
    dependencies: String,
    before: String,
    after: String,
    enemy: Id,
    from: u8,
    to: u8,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    api: u8,
    status: String,
    id: String,
    change: Change,
}

fn hash(value: &impl Serialize) -> String {
    digest(&serde_json::to_vec(&json!(value)).expect("serializable wind-up data"))
}

fn scenario(ticks: u8) -> Result<Scenario, Fault> {
    let mut case = Scenario::parse(SAMPLE.as_bytes())?;
    if ticks != 1 {
        case.content = Content::Tuned {
            version: 2,
            enemy: ENEMY,
            windup: ticks,
        };
    }
    Ok(case)
}

fn entry(index: usize) -> String {
    format!("taktvale-windup-{index:02}.json")
}

struct History {
    dependencies: String,
    initial: String,
    records: Vec<Preview>,
}

impl History {
    fn load() -> Result<Self, Fault> {
        let mut history = Self {
            dependencies: hash(&(SAMPLE, SCHEMA)),
            initial: hash(&scenario(1)?),
            records: Vec::new(),
        };
        for index in 1..=CAPACITY {
            let file = match open(&entry(index)) {
                Ok(file) => file,
                Err(e) if e.code == "artifact_missing" => continue,
                Err(e) => return Err(e),
            };
            let record: Preview = decode(&read_input(file, MAX_BYTES)?, "invalid_history")?;
            if history.records.len() + 1 != index || history.verify(&record).is_err() {
                return Err(Fault::new("invalid_history"));
            }
            history.records.push(record);
        }
        Ok(history)
    }

    fn current(&self) -> (&str, &str, u8) {
        self.records
            .last()
            .map_or((&self.initial, &self.initial, 1), |p| {
                (&p.id, &p.change.after, p.change.to)
            })
    }

    fn version(&self, id: &str) -> Result<u8, Fault> {
        if id == self.initial {
            return Ok(1);
        }
        self.records
            .iter()
            .find(|p| p.change.after == id)
            .map(|p| p.change.to)
            .ok_or_else(|| Fault::new("unknown_version"))
    }

    fn preview(&self, actor: &str, operation: Operation, to: u8) -> Result<Preview, Fault> {
        if !(1..=48).contains(&actor.len())
            || !actor
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err(Fault::at("invalid_actor", "actor"));
        }
        let (base, before, from) = self.current();
        if !(1..=MAX_WINDUP).contains(&to) || to == from {
            return Err(Fault::at("invalid_windup", "to"));
        }
        // Reserve one record so a newly accepted edit can always be undone.
        if self.records.len() + usize::from(operation == Operation::Edit) >= CAPACITY {
            return Err(Fault::new("history_limit"));
        }
        if operation == Operation::Undo && self.undo_value(base)? != to {
            return Err(Fault::new("stale_undo"));
        }
        let case = scenario(to)?;
        let after = hash(&case);
        // The whole schedule must remain legal. A changed HP outcome is reviewable.
        case.play(None)?;
        let change = Change {
            operation,
            actor: actor.into(),
            base: base.into(),
            dependencies: self.dependencies.clone(),
            before: before.into(),
            after,
            enemy: ENEMY,
            from,
            to,
        };
        Ok(Preview {
            api: 1,
            status: "ok".into(),
            id: hash(&change),
            change,
        })
    }

    fn undo_value(&self, revision: &str) -> Result<u8, Fault> {
        self.records
            .last()
            .filter(|p| p.id == revision && p.change.operation == Operation::Edit)
            .map(|p| p.change.from)
            .ok_or_else(|| Fault::new("stale_undo"))
    }

    fn verify(&self, p: &Preview) -> Result<(), Fault> {
        let change = &p.change;
        if change.base != self.current().0 || change.dependencies != self.dependencies {
            return Err(Fault::new(if change.operation == Operation::Undo {
                "stale_undo"
            } else {
                "revision_conflict"
            }));
        }
        if self.preview(&change.actor, change.operation, change.to)? != *p {
            return Err(Fault::new("preview_mismatch"));
        }
        Ok(())
    }
}

fn publish(index: usize, p: &Preview) -> Result<(), Fault> {
    let path = entry(index);
    let temp = format!(".{path}.{}.{}", std::process::id(), p.id);
    let bytes = serde_json::to_vec(p).expect("serializable preview");
    let mut file = fs::File::create_new(&temp).map_err(|_| Fault::new("storage_denied"))?;
    // A no-replace hard link publishes the complete record. Competing writers
    // with the same base must claim the same next sequence number.
    let result = file
        .write_all(&bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::hard_link(&temp, &path));
    drop(file);
    let _ = fs::remove_file(&temp);
    result.map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => Fault::new("revision_conflict"),
        _ => Fault::new("storage_write"),
    })
}

pub fn execute(
    args: &[String],
    input: impl Read,
    access: &crate::Access,
) -> Result<(u8, Value), Fault> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if let ["apply", id] = args.as_slice() {
        access.check("apply", id)?;
        let preview: Preview = decode(&read_input(input, MAX_BYTES)?, "invalid_preview")?;
        if preview.id != *id {
            return Err(Fault::new("preview_mismatch"));
        }
        let history = History::load()?;
        history.verify(&preview)?;
        publish(history.records.len() + 1, &preview)?;
        return Ok((
            0,
            json!({"revision":id,"version":preview.change.after,"windup":preview.change.to}),
        ));
    }
    let history = History::load()?;
    let (revision, version, ticks) = history.current();
    let result = match args.as_slice() {
        ["show"] => {
            json!({"revision":revision,"version":version,"windup":ticks,"scenario":scenario(ticks)?})
        }
        ["run"] => return scenario(ticks)?.play(None),
        ["run", id] => return scenario(history.version(id)?)?.play(None),
        ["preview", actor, value] => json!(history.preview(
            actor,
            Operation::Edit,
            value.parse().map_err(|_| Fault::new("invalid_windup"))?
        )?),
        ["undo", actor, base] => {
            json!(history.preview(actor, Operation::Undo, history.undo_value(base)?)?)
        }
        _ => return Err(Fault::new("usage")),
    };
    Ok((0, result))
}

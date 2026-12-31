use crate::{
    protocol::Fault,
    replay::{Differences, Replay, Run},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct End {
    boundary: u32,
    outcome: String,
}

impl End {
    fn matches<R: Replay>(&self, side: &Run<R>) -> bool {
        self.boundary == side.boundary && side.outcome() == (self.outcome.as_str(), 0)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Expectation {
    expected: End,
    observed: End,
    first_difference: Value,
    first_event_difference: Option<Value>,
}

fn valid_change(change: &Value, through: u32) -> bool {
    let Some(boundary) = change["boundary"]
        .as_u64()
        .filter(|n| *n <= u64::from(through))
    else {
        return false;
    };
    change.as_object().is_some_and(|m| m.len() == 6)
        && match change["kind"].as_str() {
            Some("input" | "events") => boundary != 0,
            Some("placement") => boundary == 0,
            Some("state") => true,
            _ => false,
        }
        && change["path"]
            .as_str()
            .is_some_and(|path| path.is_empty() || path.starts_with('/'))
        && change.get("input_index") == Some(&json!(boundary.checked_sub(1)))
        && change.get("expected").is_some()
        && change.get("observed").is_some()
        && change["expected"] != change["observed"]
}

impl Expectation {
    pub(crate) fn read<R: Replay>(request: &Value, at: Option<u32>) -> Result<Option<Self>, Fault> {
        let Some(value) = request.get("expect") else {
            return Ok(None);
        };
        let invalid = || Fault::at("invalid_project_expectation", "expect");
        let intent: Self = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        let through = intent.expected.boundary.min(intent.observed.boundary);
        if at.is_some()
            || !value.is_object()
            || request.get("expected").is_none()
            || !value["observed"].is_object()
            || !value["expected"].is_object()
            || [&intent.expected, &intent.observed]
                .iter()
                .any(|end| end.boundary > R::MAX || end.outcome != R::SUCCESS)
            || !valid_change(&intent.first_difference, through)
            || value
                .get("first_event_difference")
                .is_some_and(|event| event["kind"] != "events" || !valid_change(event, through))
        {
            return Err(invalid());
        }
        Ok(Some(intent))
    }

    pub(crate) fn matches<R: Replay>(
        &self,
        changes: &Differences,
        expected: &Run<R>,
        observed: &Run<R>,
    ) -> bool {
        self.expected.matches(expected)
            && self.observed.matches(observed)
            && changes.first.as_ref() == Some(&self.first_difference)
            && self
                .first_event_difference
                .as_ref()
                .is_none_or(|event| changes.events.as_ref() == Some(event))
    }
}

//! A read-only project request. Both dedicated checks and the suite use this loop.
use crate::{
    message::Unique,
    protocol::{self, Fault},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;

// The v1 envelope accepts two complete world saves plus the request fields.
pub(super) const MAX_BYTES: usize = 566_528;

pub(super) trait Replay: Sized {
    type Input: Serialize + Eq;
    type Events: Serialize + Eq;
    const GAME: &'static str;
    const POSITION: &'static str;
    const NAV_BUDGET: Option<u32> = None;
    const MAX: u32;
    const SAMPLE: (&'static str, &'static str);

    fn open(kind: &str, source: &Value) -> Result<Self, Fault>;
    fn rules(&self) -> u16;
    fn content(&self) -> String;
    fn finished(&self) -> bool;
    fn advance(&mut self) -> Result<(Self::Input, Self::Events), &'static str>;
    fn state(&self) -> String;
    fn trace(&self) -> String;
    fn view(&self) -> Value;
    fn outcome(&self) -> (&'static str, u8);
    fn same_state(&self, other: &Self) -> bool;
    fn placement(&self) -> Option<Value> {
        None
    }
    fn verified_inputs(&self) -> u32 {
        0
    }
}

pub(super) struct Run<R: Replay> {
    pub(super) replay: R,
    pub(super) revision: String,
    pub(super) kind: String,
    side: &'static str,
    boundary: u32,
    last: Option<(R::Input, R::Events)>,
}

impl<R: Replay> Run<R> {
    pub(super) fn open(source: &Value, side: &'static str) -> Result<Self, Fault> {
        let fields = source
            .as_object()
            .filter(|m| m.len() == 1)
            .ok_or_else(|| Fault::at("invalid_project_source", side))?;
        let (key, value) = fields.iter().next().unwrap();
        let sample;
        let (kind, data) = if key == "sample" && value == true {
            sample = serde_json::from_str(R::SAMPLE.1).expect("embedded project sample");
            (R::SAMPLE.0, &sample)
        } else {
            (key.as_str(), value)
        };
        if !data.is_object() {
            return Err(Fault::at("invalid_project_source", side));
        }
        let replay = R::open(kind, data).map_err(|e| Fault {
            field: Some(side.into()),
            ..e
        })?;
        let bytes = serde_json::to_vec(&("taktvale-project-1", R::GAME, kind, data)).unwrap();
        Ok(Self {
            replay,
            revision: protocol::digest(&bytes),
            kind: kind.into(),
            side,
            boundary: 0,
            last: None,
        })
    }

    fn step(&mut self) -> Result<(), Fault> {
        self.last = Some(
            self.replay
                .advance()
                .map_err(|code| Fault::at(code, self.side))?,
        );
        self.boundary += 1;
        Ok(())
    }

    fn outcome(&self) -> (&'static str, u8) {
        if self.replay.finished() {
            self.replay.outcome()
        } else {
            ("prefix", 0)
        }
    }

    fn report(&self, inspect: bool) -> Value {
        let mut report = json!({
            "source":self.kind, "revision":self.revision, "rules":self.replay.rules(),
            "content":self.replay.content(), "outcome":self.outcome().0,
            "position":{"kind":R::POSITION,"boundary":self.boundary,"oldest":0,"at_end":self.replay.finished()},
            "work":{"inputs":self.boundary,"save_verified_inputs":self.replay.verified_inputs()},
            "state":self.replay.state(),"trace":self.replay.trace(), "view":self.replay.view()
        });
        if let Some(placement) = self.replay.placement() {
            report["position"]["placement"] = placement;
        }
        if inspect {
            report["transition"] = json!(self.last.as_ref().map(|(input, events)| json!({
                "index":self.boundary-1, "input":input, "events":events
            })));
        }
        report
    }
}

fn difference<R: Replay>(expected: &Run<R>, observed: &Run<R>) -> Option<Value> {
    let boundary = observed.boundary;
    let changed = |kind, a: Value, b: Value| {
        let mut change = protocol::change(&a, &b, &mut String::new());
        change["kind"] = json!(kind);
        change["boundary"] = json!(boundary);
        change["input_index"] = json!(boundary.checked_sub(1));
        Some(change)
    };
    if let (Some((a, x)), Some((b, y))) = (&expected.last, &observed.last) {
        if a != b {
            return changed("input", json!(a), json!(b));
        }
        if x != y {
            // Combat start markers are skipped by the historical event format.
            let (left, right) = (json!(x), json!(y));
            if left != right {
                return changed("events", left, right);
            }
        }
    }
    if boundary == 0
        && let (Some(a), Some(b)) = (expected.replay.placement(), observed.replay.placement())
        && a != b
    {
        return changed("placement", a, b);
    }
    if !expected.replay.same_state(&observed.replay) {
        let a = expected.replay.view();
        let b = observed.replay.view();
        if a != b {
            return changed("state", a, b);
        }
        return changed(
            "state",
            json!(expected.replay.state()),
            json!(observed.replay.state()),
        );
    }
    None
}

pub(super) fn run<R: Replay>(request: &Value, at: Option<u32>) -> Result<(u8, Value), Fault> {
    if at.is_some_and(|n| n > R::MAX) {
        return Err(Fault::new("invalid_boundary"));
    }
    let mut observed = Run::<R>::open(&request["observed"], "observed")?;
    let mut expected = request
        .get("expected")
        .map(|v| Run::<R>::open(v, "expected"))
        .transpose()?;
    let mut first = expected.as_ref().and_then(|e| difference(e, &observed));
    let mut unavailable = None;
    let mut boundary = 0;
    while at.is_none_or(|limit| boundary < limit) {
        let done = observed.replay.finished();
        let other_done = expected.as_ref().is_none_or(|e| e.replay.finished());
        if done && other_done && at.is_none() {
            break;
        }
        if unavailable.is_none() && (done || (other_done && expected.is_some())) {
            let side = match (done, other_done && expected.is_some()) {
                (true, true) => "both",
                (true, false) => "observed",
                _ => "expected",
            };
            unavailable =
                Some(json!({"code":"prefix_unavailable","side":side,"boundary":boundary+1}));
        }
        if done && other_done {
            break;
        }
        if !done {
            observed.step()?;
        }
        if let Some(e) = &mut expected
            && !other_done
        {
            e.step()?;
            if !done && first.is_none() {
                first = difference(e, &observed);
            }
        }
        boundary += 1;
    }
    let comparison = expected.as_ref().map(|e| {
        json!({
            "through":e.boundary.min(observed.boundary),
            "placement_compared":e.replay.placement().is_some() && observed.replay.placement().is_some(),
            "revision_changed":e.revision!=observed.revision,
            "content_changed":e.replay.content()!=observed.replay.content(),
            "first_difference":first
        })
    });
    let exit = if first.is_some() {
        3
    } else if unavailable.is_some() {
        5
    } else if at.is_none() {
        let observed_code = observed.outcome().1;
        let expected_code = expected.as_ref().map_or(0, |e| e.outcome().1);
        if [observed_code, expected_code].contains(&3) {
            3
        } else {
            observed_code.max(expected_code)
        }
    } else {
        0
    };
    Ok((
        exit,
        json!({
            "version":1, "game":R::GAME, "operation":if at.is_some() {"inspect"} else {"check"},
            "requested_boundary":at, "observed":observed.report(at.is_some()),
            "expected":expected.as_ref().map(|e|e.report(at.is_some())),
            "comparison":comparison, "unavailable":unavailable
        }),
    ))
}

pub(super) fn parse(args: &[String]) -> Result<Option<u32>, Fault> {
    match args {
        [op] if op == "check" => Ok(None),
        [op, raw] if op == "inspect" => raw
            .parse()
            .map(Some)
            .map_err(|_| Fault::new("invalid_boundary")),
        [op, ..] if op == "capture" => Err(Fault::new("unsupported_operation")),
        _ => Err(Fault::new("usage")),
    }
}

pub(super) fn request(input: impl Read, extra: &[&str]) -> Result<Value, Fault> {
    let bytes = protocol::read_input(input, MAX_BYTES as u64)?;
    let Unique(request) =
        serde_json::from_slice(&bytes).map_err(|_| Fault::new("invalid_project_request"))?;
    if request.as_object().is_none_or(|m| {
        m.keys().any(|k| {
            !matches!(k.as_str(), "game" | "version" | "observed") && !extra.contains(&k.as_str())
        })
    }) {
        return Err(Fault::new("invalid_project_request"));
    }
    if request["version"] != 1 {
        return Err(Fault::new("project_version"));
    }
    Ok(request)
}

pub(super) fn classify<R: Replay>(
    result: Result<(u8, Value), Fault>,
) -> Result<(u8, Value), Fault> {
    match result {
        Err(e) if e.code == "navigation_budget" => {
            let Some(budget) = R::NAV_BUDGET else {
                return Err(e);
            };
            Ok((5, json!({"version":1,"error":e,"navigation_budget":budget})))
        }
        Err(e) if matches!(e.code, "cue_unreached" | "prefix_unavailable") => {
            Ok((5, json!({"version":1,"error":e})))
        }
        Err(e) if e.code == "composition_diverged" => Ok((1, json!({"version":1,"error":e}))),
        Err(e) if matches!(e.code, "unbalanced_stock" | "brief_failed") => {
            Ok((3, json!({"version":1,"error":e})))
        }
        result => result,
    }
}

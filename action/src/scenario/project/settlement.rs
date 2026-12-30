#[cfg(taktvale_suite)]
use super::store;
use super::{camp, replay::Replay};
use crate::protocol::Fault;
use camp::{Camp, History, Input, Plan, Reply, brief::Brief};
use serde_json::{Value, json};

pub(super) struct Settlement {
    camp: Camp,
    inputs: std::vec::IntoIter<Input>,
    history: History,
}

#[cfg(taktvale_suite)]
impl store::Source for Settlement {
    type Prefix = Plan;

    fn prefix(self, through: u32) -> Result<Self::Prefix, Fault> {
        if through as usize > self.inputs.len() {
            return Err(store::missing(self.inputs.len() as u32 + 1));
        }
        Ok(Plan {
            map: self.camp.map().clone(),
            inputs: self.inputs.take(through as usize).collect(),
        })
    }
}

impl Replay for Settlement {
    type Input = Input;
    type Events = Reply;
    const GAME: &'static str = "alder-reach";
    const SUCCESS: &'static str = "plan_replayed";
    const POSITION: &'static str = "input_cursor";
    const MAX: u32 = camp::MAX_ACTIONS as u32;
    const SAMPLE: (&'static str, &'static str) = ("plan", camp::SAMPLE);

    fn open(kind: &str, source: &Value) -> Result<Self, Fault> {
        let plan = match kind {
            "plan" => {
                let plan = super::replay::diagnostic::read(source, Plan::read)?;
                let canonical = json!(plan);
                if canonical != *source {
                    return Err(crate::protocol::mismatch(
                        "invalid_camp",
                        source,
                        &canonical,
                    ));
                }
                plan
            }
            "brief" => {
                let brief = super::replay::diagnostic::read(source, Brief::read).map_err(|e| {
                    match e.code {
                        "invalid_step" | "step_limit" => Fault::at(e.code, "steps"),
                        "brief_version" => Fault::at(e.code, "version"),
                        _ => e,
                    }
                })?;
                let mut canonical = json!(brief);
                if source.get("map").is_none() {
                    canonical.as_object_mut().unwrap().remove("map");
                }
                if canonical != *source {
                    return Err(crate::protocol::mismatch(
                        "invalid_camp_brief",
                        source,
                        &canonical,
                    ));
                }
                brief
                    .compose()
                    .map_err(|problem| Fault {
                        detail: Some(Box::new(json!(problem))),
                        ..Fault::new("brief_failed")
                    })?
                    .plan
            }
            _ => return Err(Fault::new("unsupported_source")),
        };
        let camp = Camp::new(plan.map).map_err(Fault::new)?;
        let history = History::new(&camp);
        Ok(Self {
            camp,
            inputs: plan.inputs.into_iter(),
            history,
        })
    }
    fn rules(&self) -> u16 {
        self.camp.map().rules
    }
    fn content(&self) -> String {
        self.camp.map().digest()
    }
    fn finished(&self) -> bool {
        self.inputs.len() == 0
    }
    fn advance(&mut self) -> Result<(Input, Reply), &'static str> {
        let input = self.inputs.next().ok_or("end_of_plan")?;
        let reply = self.camp.apply(input);
        self.history.record(&self.camp, input, &reply)?;
        Ok((input, reply))
    }
    fn state(&self) -> String {
        self.camp.digest()
    }
    fn trace(&self) -> String {
        self.history.digest()
    }
    fn view(&self) -> Value {
        self.camp.view()
    }
    fn same_state(&self, other: &Self) -> bool {
        self.camp == other.camp
    }
    fn outcome(&self) -> (&'static str, u8) {
        ("plan_replayed", 0)
    }
}

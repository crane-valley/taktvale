use super::*;
use serde_json::{Value, json};
use taktvale_host::project::{Failure, Proposal, View};

const ALL: (u64, usize) = (u64::MAX, usize::MAX);

fn trace(journal: &Store) -> Option<String> {
    let mut replay = Store::new(journal.start().to_vec()).ok()?;
    let mut history = Some(History::new(replay.camp()));
    let (_, log) = journal.part(0, ALL.0, ALL.1);
    replay
        .replay(log, |camp, event, reply| {
            history = history.take().and_then(|mut history| match event {
                Event::Input(input) => history.record(camp, input, &reply).ok().map(|()| history),
                Event::Freight(_) => None,
            });
        })
        .ok()?;
    history.map(|history| history.digest())
}

impl Proposal for Plan {
    type World = Camp;
    const GAME: &'static str = "alder-reach";

    fn journal(&self) -> Result<Store, Failure> {
        if self.inputs.len() > MAX_ACTIONS {
            return Err(Failure::Source("camp_limit"));
        }
        if json(self)?.len() > MAX_BYTES {
            return Err(Failure::Source("input_limit"));
        }
        if !self.inputs.iter().all(Input::valid) {
            return Err(Failure::Source("invalid_operation"));
        }
        let mut journal = found(&self.map).map_err(|_| Failure::Source("invalid_camp"))?;
        journal.run_plan(self, self.inputs.len())?;
        Ok(journal)
    }

    fn view(journal: &Store) -> View {
        let camp = journal.camp();
        View {
            state: camp.digest(),
            trace: trace(journal),
            native: json!({
                "kind":"input_cursor", "map":camp.map().digest(), "rules":camp.map().rules,
                "tick":camp.tick(), "orders":camp.progress()
            }),
        }
    }

    fn effects(stored: &Store, proposed: &Store) -> Result<Value, &'static str> {
        let from = proposed
            .since(stored.position())
            .ok_or("history_mismatch")?;
        let mut after = stored.copy().map_err(|_| "store_unavailable")?;
        let mut acks = vec![];
        let mut statuses = vec![];
        let mut problem = None;
        after
            .replay(proposed.part(from, ALL.0, ALL.1).1, |_, event, reply| {
                if let Event::Input(Input::Ack(key)) = event {
                    if reply.status != Status::Acknowledged {
                        problem = Some("invalid_acknowledgement");
                    }
                    let index = stored.cursor() + statuses.len() as u64;
                    acks.push(json!({"index":index,"key":key}));
                }
                statuses.push(reply.status);
            })
            .map_err(|_| "history_mismatch")?;
        match problem {
            Some(reason) => Err(reason),
            None => Ok(json!({"acknowledgements":acks,"statuses":statuses})),
        }
    }
}

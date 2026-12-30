use super::*;
use crate::project::{
    Attempt, Failure, Position, Prepared, Report, Request as ProjectRequest, Selection, Target,
    WriteStage,
};
use serde_json::json;

fn position(image: &Image, ordinal: u64, tip: Hash, trace: Option<String>) -> Position {
    let delivered: Vec<_> = image.delivered().collect();
    Position {
        boundary: image.cursor,
        phase: if delivered.is_empty() {
            "input_boundary"
        } else {
            "delivered_pending_ack"
        },
        ordinal,
        tip: codec::hex(tip),
        state: image.camp.digest(),
        trace,
        native: json!({
            "kind":"input_cursor", "map":image.camp.map().digest(), "rules":image.camp.map().rules,
            "tick":image.camp.tick(), "orders":image.camp.progress(), "receivers":image.receivers,
            "delivered_pending_ack":delivered
        }),
    }
}

fn selection(head: &Frame<Head>, actual: &Recovery, trace: Option<String>) -> Selection {
    Selection {
        selected: position(&actual.image, head.at, head.link, trace),
        pending_repairs: actual
            .repairs
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
    }
}

struct Projection {
    image: Image,
    at: u64,
    tip: Hash,
    history: History,
}

impl Projection {
    fn start(map: &Map) -> io::Result<Self> {
        let image = Image::start(map.clone())?;
        Ok(Self {
            history: History::new(&image.camp),
            tip: codec::hash(&image)?,
            image,
            at: 0,
        })
    }
    fn matches(&self, head: &Frame<Head>) -> io::Result<bool> {
        Ok(self.at == head.at
            && self.tip == head.link
            && codec::hash(&self.image)? == head.item.image)
    }
    fn followed_by_delivery(&self, head: &Frame<Head>, selected: &Image) -> io::Result<bool> {
        if self.image.cursor == selected.cursor && self.at + 1 == head.at {
            for receipt in selected.delivered() {
                let key = receipt.request.id;
                if self.image.delivery(Input::Ack(key)).is_some() {
                    let change =
                        prepare_event(&self.image, self.at, self.tip, Event::Deliver(key))?;
                    if change.tip == head.link && change.image == head.item.image {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
    fn advance(&mut self, event: Event) -> Result<Reply, Failure> {
        let pending = prepare_event(&self.image, self.at, self.tip, event)?;
        self.image = pending.next;
        self.tip = pending.tip;
        self.at += 1;
        if let Event::Input(input) = event {
            self.history
                .record(&self.image.camp, input, &pending.result)
                .map_err(Failure::Source)?;
        }
        Ok(pending.result)
    }
}

impl Target for Plan {
    fn project(&self, request: ProjectRequest<'_>) -> Result<Report, Failure> {
        if self.inputs.len() > MAX_ACTIONS {
            return Err(Failure::Source("camp_limit"));
        }
        if codec::json(self)?.len() > MAX_BYTES {
            return Err(Failure::Source("input_limit"));
        }
        if !self.inputs.iter().all(Input::valid) {
            return Err(Failure::Source("invalid_operation"));
        }
        let mut preview =
            Projection::start(&self.map).map_err(|_| Failure::Source("invalid_camp"))?;
        request.run("alder-reach", |reader| {
            let (head, recovered) = Store::read_head(reader)?;
            let cursor = recovered.image.cursor;
            let mut trace = preview.matches(&head)?.then(|| preview.history.digest());
            let mut tips = Vec::new();
            let mut acks = Vec::new();
            let mut statuses = Vec::new();
            let mut problem = None;
            for &input in &self.inputs {
                let index = preview.image.cursor;
                let delivery = preview.image.delivery(input);
                let publish_delivery = delivery.is_some() && preview.at >= head.at;
                if let Some(key) = delivery {
                    preview.advance(Event::Deliver(key))?;
                    // The head can select the notification without selecting its acknowledgement.
                    if preview.matches(&head)? {
                        trace = Some(preview.history.digest());
                    }
                }
                if index >= cursor
                    && let Input::Ack(key) = input
                {
                    if preview.image.camp.lookup(key).is_none() {
                        problem = Some("receipt_unavailable");
                    }
                    acks.push(json!({"index":index,"key":key,"publish_delivery":publish_delivery}));
                }
                let reply = preview.advance(Event::Input(input))?;
                if preview.matches(&head)? {
                    trace = Some(preview.history.digest());
                }
                if index >= cursor {
                    if matches!(input, Input::Ack(_)) && reply.status != Status::Acknowledged {
                        problem.get_or_insert("invalid_acknowledgement");
                    }
                    tips.push(preview.tip);
                    statuses.push(reply.status);
                }
            }
            if recovered.image.camp.map() != &self.map {
                problem = Some("map_mismatch");
            } else if trace.is_none() {
                // An earlier batch may end one native delivery behind the selected head.
                if preview.followed_by_delivery(&head, &recovered.image)? {
                    trace = Some(preview.history.digest());
                } else {
                    problem = Some("history_mismatch");
                }
            }
            let end_trace = preview.history.digest();
            let current = selection(&head, &recovered, trace);
            let effects = json!({"acknowledgements":acks,"statuses":statuses,
                    "origin":head.item.origin,"checkpoint_repairs":current.pending_repairs});
            Ok(Prepared {
                current,
                target: position(
                    &preview.image,
                    preview.at,
                    preview.tip,
                    Some(end_trace.clone()),
                ),
                problem,
                effects,
                publish: move |files, attempt: &mut Attempt| {
                    let mut writer = Store::attach(files, head, recovered);
                    for (&input, tip) in self.inputs[cursor as usize..].iter().zip(tips) {
                        attempt.attempting_through = writer.cursor() + 1;
                        writer.step(&writer.tip(), input)?;
                        attempt.completed_through = writer.cursor();
                        attempt.completed_ordinal = writer.at;
                        if writer.tip != tip {
                            return Err(invalid("Unexpected settlement publication"));
                        }
                    }
                    attempt.stage = WriteStage::Readback;
                    #[cfg(test)]
                    files::faults::point("project", "readback")?;
                    let (head, actual) = Store::read_head(writer.files.reader())?;
                    let trace = preview.matches(&head)?.then_some(end_trace);
                    Ok(selection(&head, &actual, trace))
                },
            })
        })
    }
}

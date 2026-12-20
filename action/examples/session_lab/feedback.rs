use super::{Event, RESUME, Result, START_OUTAGE, link::Link};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Profile {
    Original,
    Feedback,
    Capture { slot: usize, duplicate: bool },
}

#[derive(Serialize)]
struct Effect {
    tick: u32,
    connection: u32,
    index: usize,
    event: Event,
}

pub(super) struct Stream {
    pub(super) acks: Link<(u32, usize)>,
    pub(super) next: usize,
    pub(super) sent: usize,
    effects: Vec<Effect>,
    injected: bool,
}

impl Stream {
    pub(super) fn new(slot: u8) -> Self {
        Self {
            acks: Link::new(7919 + u32::from(slot)),
            next: 0,
            sent: 0,
            effects: vec![],
            injected: false,
        }
    }

    pub(super) fn receive(
        &mut self,
        connection: u32,
        (generation, next): (u32, usize),
    ) -> Result<()> {
        if generation == connection {
            if next > self.sent {
                return Err("Acknowledgement beyond published range".into());
            }
            self.next = self.next.max(next);
        }
        Ok(())
    }

    pub(super) fn present(
        &mut self,
        tick: u32,
        connection: u32,
        numbered: &[(usize, Event)],
        duplicate: bool,
    ) {
        for (index, event) in numbered {
            let effect = || Effect {
                tick,
                connection,
                index: *index,
                event: event.clone(),
            };
            self.effects.push(effect());
            // The negative control repeats one presentation without corrupting the network cursor.
            if duplicate && tick >= RESUME && !self.injected {
                self.effects.push(effect());
                self.injected = true;
            }
        }
    }

    pub(super) fn verify(&self, confirmed: &[Event]) -> Result<()> {
        if self.effects.len() != confirmed.len()
            || self
                .effects
                .iter()
                .enumerate()
                .any(|(i, e)| e.index != i || e.event != confirmed[i])
        {
            return Err("Incorrect effect count, index or contents".into());
        }
        Ok(())
    }

    pub(super) fn capture(
        &self,
        slot: usize,
        through: u32,
        ticks: &[u32],
        confirmed: &[Event],
        duplicate: bool,
    ) -> Result<Value> {
        if confirmed.is_empty() || self.injected != duplicate {
            return Err("No suitable effect for this capture".into());
        }
        let connections = if slot == 1 {
            json!([{"tick":0,"connection":1},{"tick":START_OUTAGE,"connection":0},{"tick":RESUME,"connection":2}])
        } else {
            json!([{"tick":0,"connection":1}])
        };
        let records: Vec<_> = ticks
            .iter()
            .zip(confirmed)
            .map(|(tick, event)| json!({"tick":tick,"event":event}))
            .collect();
        Ok(
            json!({"version":1,"slot":slot,"through":through,"connections":connections,"confirmed":records,"applied":self.effects}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_or_impossible_acknowledgements_cannot_skip_events() {
        let mut stream = Stream::new(1);
        stream.sent = 10;
        stream.receive(1, (1, 5)).unwrap();
        stream.receive(1, (1, 3)).unwrap();
        stream.receive(2, (1, 9)).unwrap();
        assert!(stream.receive(2, (2, 11)).is_err());
        assert_eq!(stream.next, 5);
        stream.receive(2, (2, 10)).unwrap();
        assert_eq!(stream.next, 10);
    }

    #[test]
    fn repeated_presentation_is_a_failure_even_when_the_cursor_matches() {
        let mut stream = Stream::new(1);
        let e = Event::Death(taktvale_action::Id(2, 1));
        stream.present(RESUME, 2, &[(0, e.clone())], true);
        assert!(stream.verify(&[e]).is_err());
    }
}

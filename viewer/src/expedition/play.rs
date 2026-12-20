use anyhow::{Result, anyhow, ensure};
use serde_json::{Value, json};
use taktvale_action::{
    room3::{Events, Room, State},
    space3::Input,
};
use taktvale_history::{History, Ticket, WINDOW};

pub struct Play {
    trace: History<State, Input, Events>,
    pub start: State,
    pub tick_input: Input,
    pub facing: f32,
    pub stride: f32,
}
fn failure(err: taktvale_history::Error) -> anyhow::Error {
    anyhow!("History rejected the request: {err:?}")
}

impl Play {
    pub fn new(room: &Room) -> Self {
        let state = room.initial();
        Self {
            trace: History::new(0, state),
            start: state,
            tick_input: Input::default(),
            facing: 0.,
            stride: 0.,
        }
    }
    pub fn state(&self) -> State {
        self.trace.state()
    }
    pub fn events(&self) -> Option<&Events> {
        self.trace.entries().last().map(|e| &e.events)
    }
    pub fn sample(room: &Room, tick: u32) -> Result<Self> {
        ensure!((tick as usize) < room.inputs().len(), "Tick outside route");
        let mut play = Self::new(room);
        for &i in &room.inputs()[..=tick as usize] {
            play.step(room, i)?;
        }
        Ok(play)
    }
    fn apply(&mut self, room: &Room, ticket: Ticket) -> Result<()> {
        let (mut state, inputs) = self.trace.request(ticket).map_err(failure)?;
        let mut rows = Vec::with_capacity(inputs.len());
        for &input in inputs {
            let result = room.step(state, input);
            let (next, events) = match result {
                Ok(pair) => pair,
                Err(e) => {
                    self.trace.reject(ticket).map_err(failure)?;
                    return Err(e.into());
                }
            };
            state = next;
            rows.push((state, events));
        }
        self.trace.commit(ticket, rows).map_err(failure)?;
        Ok(())
    }

    pub fn step(&mut self, room: &Room, input: Input) -> Result<()> {
        if self.trace.entries().len() == WINDOW {
            self.trace
                .confirm(self.trace.first() + 1)
                .map_err(failure)?;
        }
        let before = self.state();
        let ticket = self.trace.append(&[input]).map_err(failure)?;
        self.apply(room, ticket)?;
        self.start = before;
        self.tick_input = input;
        let after = self.state();
        if input.x != 0 || input.z != 0 {
            self.facing = (-f32::from(input.x)).atan2(-f32::from(input.z));
        }
        let p = before.body.feet().world();
        let q = after.body.feet().world();
        let travel = ((p[0] - q[0]) as f32).hypot((p[2] - q[2]) as f32);
        self.stride = if (1.0..500.).contains(&travel) {
            (self.stride + travel / 1240.).rem_euclid(std::f32::consts::TAU)
        } else {
            0.
        };
        Ok(())
    }
    pub fn record(&self) -> Value {
        json!({"tick":self.start.tick,"before":self.start,"input":self.tick_input,
            "events":self.events(),"after":self.state()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::room3::SAMPLE;
    #[test]
    fn shared_history_replays_and_repairs_a_jump() {
        let room = Room::read(SAMPLE.as_bytes()).unwrap();
        let mut sim = Play::sample(&room, 151).unwrap();
        let original = sim.state();
        let input = room.inputs()[142];
        let old = sim
            .trace
            .edit(
                142,
                Input {
                    jump: false,
                    ..input
                },
            )
            .unwrap();
        sim.apply(&room, old).unwrap();
        assert_ne!(sim.state(), original);
        let fresh = sim.trace.edit(142, input).unwrap();
        sim.apply(&room, fresh).unwrap();
        assert_eq!(sim.state(), original);
        assert!(sim.trace.commit(old, vec![]).is_err());
        let history = sim.trace.confirm(152).unwrap();
        assert_eq!(history.len(), WINDOW);
        for (tick, event) in history {
            let fresh = Play::sample(&room, tick).unwrap();
            assert_eq!(fresh.events(), Some(&event));
        }
        assert!(sim.trace.edit(142, input).is_err());
    }

    #[test]
    fn every_displayed_frame_matches_an_independent_fresh_run() {
        let room = Room::read(SAMPLE.as_bytes()).unwrap();
        let mut sim = Play::new(&room);
        let mut state = room.initial();
        for &input in room.inputs() {
            let (next, events) = room.step(state, input).unwrap();
            sim.step(&room, input).unwrap();
            assert_eq!(sim.start, state);
            assert_eq!(sim.state(), next);
            assert_eq!(sim.events(), Some(&events));
            state = next;
        }
        assert!(room.complete(state));
    }
}

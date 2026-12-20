use crate::play::Play;
use anyhow::{Result, ensure};
use std::{fs::File, io::Write, path::Path};
use taktvale_action::{
    room3::{Leg, MAX_LEGS, MAX_TICKS, Room, State},
    space3::Input,
};

#[derive(Default)]
pub struct Tape {
    legs: Vec<Leg>,
    ticks: usize,
    sealed: bool,
}
impl Tape {
    pub fn full(&self) -> bool {
        self.sealed || self.ticks == MAX_TICKS
    }
    pub fn push(&mut self, input: Input) -> bool {
        if self.full() {
            return false;
        }
        if let Some(prev) = self.legs.last_mut()
            && !input.jump
            && (prev.x, prev.z) == (input.x, input.z)
        {
            prev.ticks += 1;
        } else if self.legs.len() < MAX_LEGS {
            self.legs.push(Leg {
                ticks: 1,
                x: input.x,
                z: input.z,
                jump: input.jump,
            });
        } else {
            self.sealed = true;
            return false;
        }
        self.ticks += 1;
        true
    }

    fn encode(&self, room: &Room, expected: State) -> Result<Vec<u8>> {
        ensure!(
            self.ticks > 0,
            "Nothing recorded. Press Tab to start or N to step."
        );
        let mut scene = room.scene().clone();
        scene.route.clone_from(&self.legs);
        let mut bytes = serde_json::to_vec(&scene)?;
        bytes.push(b'\n');
        let replay = Room::read(&bytes)?;
        let last = Play::sample(&replay, self.ticks as u32 - 1)?;
        ensure!(
            last.state() == expected,
            "Replayed state differs from the recording"
        );
        Ok(bytes)
    }

    pub fn save(&self, room: &Room, expected: State, path: &Path) -> Result<()> {
        let bytes = self.encode(room, expected)?;
        let mut out = File::create_new(path)?;
        out.write_all(&bytes)?;
        out.sync_all()?;
        println!(
            "{}",
            serde_json::json!({"ticks":self.ticks,"legs":self.legs.len(),"complete":room.complete(expected)})
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::room3::SAMPLE;
    #[test]
    fn keeps_jump_edges_and_leg_bounds() {
        let room = Room::read(SAMPLE.as_bytes()).unwrap();
        let mut t = Tape::default();
        let mut p = Play::new(&room);
        assert!(t.encode(&room, p.state()).is_err());
        for &input in room.inputs() {
            assert!(t.push(input));
            p.step(&room, input).unwrap();
        }
        let roundtrip = Room::read(&t.encode(&room, p.state()).unwrap()).unwrap();
        assert_eq!(room.scene(), roundtrip.scene());
        assert!(t.encode(&room, room.initial()).is_err());
        let mut t = Tape::default();
        for _ in 0..MAX_LEGS {
            assert!(t.push(Input {
                jump: true,
                ..Default::default()
            }));
        }
        assert!(t.push(Input::default()));
        assert!(!t.push(Input {
            jump: true,
            ..Default::default()
        }));
        assert!(!t.push(Input::default()));
        assert!(t.full());
        assert_eq!(t.ticks, MAX_LEGS + 1);
        let mut t = Tape::default();
        for _ in 0..MAX_TICKS {
            assert!(t.push(Input::default()));
        }
        assert!(!t.push(Input::default()));
        assert!(t.full());
        assert_eq!(t.legs.len(), 1);
    }
}

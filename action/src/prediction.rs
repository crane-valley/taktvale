//! Reversible presentation for a single player. Never feeds the authority.
use crate::{Action, Arena, Command, Error, Id, Side};
use serde::{Deserialize, Serialize};

pub const MAX_AHEAD: usize = 24;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pose {
    pub x: u8,
    pub y: u8,
    pub dodge: u32,
    pub recovery: u32,
}

impl Arena {
    /// None means there is no live player at the requested generation.
    pub fn pose(&self, actor: Id) -> Option<Pose> {
        let f = self.get(actor).ok()?;
        (f.side == Side::Player).then(|| Pose {
            x: f.x,
            y: f.y,
            dodge: f.dodge_until.saturating_sub(self.tick),
            recovery: f.attack.map_or(0, |a| {
                (u32::from(f.windup) + 3).saturating_sub(self.tick - a.start)
            }),
        })
    }

    /// The first entry targets this snapshot's next input tick. Neutral entries
    /// advance timers. Ignore busy inputs exactly as session admission does.
    pub fn preview_local(
        &self,
        actor: Id,
        actions: &[Option<Action>],
    ) -> Result<Option<Pose>, Error> {
        if actions.len() > MAX_AHEAD {
            return Err(Error::TickLimit);
        }
        if self.pose(actor).is_none() {
            return Ok(None);
        }
        // The current rules have no pushing. Removing all other actors keeps
        // speculative hits, deaths and enemy bot decisions out of this path.
        let mut scratch = *self;
        for (index, slot) in scratch.slots.iter_mut().enumerate() {
            if index != usize::from(actor.0) {
                slot.fighter = None;
            }
        }
        for &action in actions {
            let command = action
                .filter(|_| scratch.ready_players().next().is_some())
                .map(|action| Command { actor, action });
            scratch.step(command.as_slice())?;
        }
        Ok(scratch.pose(actor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speculative_replay_is_bounded_and_never_resolves_damage() {
        use Action::*;
        let mut a = Arena::default();
        let player = a.spawn(0, Side::Player, 0, 0, 1).unwrap();
        let enemy = a.spawn(1, Side::Enemy, 0, 0, 1).unwrap();
        let original = a;
        let input = [Some(Attack), Some(Right), None, None, None, Some(Down)];
        assert_eq!(
            a.preview_local(player, &input[..1])
                .unwrap()
                .unwrap()
                .recovery,
            3
        );
        let expected = Pose {
            x: 0,
            y: 1,
            dodge: 0,
            recovery: 0,
        };
        for _ in 0..2 {
            assert_eq!(a.preview_local(player, &input), Ok(Some(expected)));
        }
        assert_eq!(a, original);
        assert_eq!(a.preview_local(enemy, &input), Ok(None));
        assert_eq!(a.preview_local(player, &[None; 25]), Err(Error::TickLimit));
        assert!(a.preview_local(player, &[None; 24]).is_ok());
        a.step(&[]).unwrap();
        a.step(&[]).unwrap();
        assert_eq!(a.preview_local(player, &input), Ok(None));
    }

    #[test]
    fn snapshot_already_contains_the_previous_action() {
        let mut a = Arena::default();
        let actor = a.spawn(0, Side::Player, 1, 2, 10).unwrap();
        a.step(&[Command {
            actor,
            action: Action::Dodge,
        }])
        .unwrap();
        let actions = [Some(Action::Right), Some(Action::Up)];
        assert_eq!(a.pose(actor).unwrap().dodge, 1);
        let pose = a.preview_local(actor, &actions).unwrap().unwrap();
        assert_eq!(
            pose,
            Pose {
                x: 1,
                y: 1,
                recovery: 0,
                dodge: 0
            }
        );
    }
}

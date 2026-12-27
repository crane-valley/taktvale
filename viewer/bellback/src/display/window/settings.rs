use super::{KeyCode::*, Playback};
use crate::player_services::{Bindings, Cue, Menu, Slot, Text};
use taktvale_action::frontier::Effect;

pub(super) const BINDINGS: Bindings = &[
    (KeyW, Text::Forward, Slot::MoveUp),
    (KeyS, Text::Back, Slot::MoveDown),
    (KeyA, Text::Left, Slot::MoveLeft),
    (KeyD, Text::Right, Slot::MoveRight),
    (KeyE, Text::Use, Slot::West),
    (KeyQ, Text::Eat, Slot::North),
    (KeyJ, Text::Light, Slot::RB),
    (KeyK, Text::Heavy, Slot::RT),
    (Space, Text::Jump, Slot::South),
    (ShiftLeft, Text::Dodge, Slot::East),
    (ShiftRight, Text::AltDodge, Slot::LB),
    (KeyG, Text::Guide, Slot::Up),
    (Tab, Text::Pause, Slot::View),
    (KeyV, Text::Markers, Slot::Down),
    (KeyH, Text::Hints, Slot::LS),
    (KeyR, Text::Replay, Slot::RS),
];

pub(super) fn committed(menu: &mut Menu, tape: &Playback, seat: usize) {
    if let Some(fight) = &tape.events {
        if fight.defeat {
            menu.cue(Cue::Finish);
        } else if fight.strikes.iter().any(|hit| hit.target as usize == seat) {
            menu.cue(Cue::Warn);
        } else if !fight.strikes.is_empty() {
            menu.cue(Cue::Impact);
        } else if fight.dodges.contains(&(seat as u8)) {
            menu.cue(Cue::Step);
        }
    }
    if let Some(action) = tape
        .activity
        .actions
        .iter()
        .find(|a| a.slot as usize == seat)
    {
        match action.effect {
            Effect::Delivered => menu.cue(Cue::Finish),
            Effect::Gathered | Effect::Ate => menu.cue(Cue::Gather),
            Effect::Forged | Effect::Built => menu.cue(Cue::Build),
            Effect::Entered | Effect::Reached => menu.cue(Cue::Select),
            _ => {}
        }
    }
}

use super::{KeyCode::*, Playback};
use crate::player_services::{Bindings, Cue, Menu};
use taktvale_action::frontier::Effect;

pub(super) const BINDINGS: Bindings = &[
    (KeyW, "MOVE FORWARD"),
    (KeyS, "MOVE BACK"),
    (KeyA, "MOVE LEFT"),
    (KeyD, "MOVE RIGHT"),
    (KeyE, "USE"),
    (KeyQ, "EAT"),
    (KeyJ, "LIGHT ATTACK"),
    (KeyK, "HEAVY ATTACK"),
    (Space, "JUMP OR PLAYBACK"),
    (ShiftLeft, "DODGE"),
    (ShiftRight, "DODGE ALTERNATE"),
    (KeyG, "TOGGLE GUIDE"),
    (Tab, "LOCAL PAUSE"),
    (KeyV, "MARKERS"),
    (KeyH, "HINTS"),
    (KeyR, "REPLAY"),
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

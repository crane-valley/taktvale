use crate::{
    Key,
    player_services::{Bindings, Slot, Text},
};

pub(super) const BINDINGS: Bindings = &[
    (Key::KeyW, Text::Forward, Slot::MoveUp),
    (Key::KeyS, Text::Back, Slot::MoveDown),
    (Key::KeyA, Text::Left, Slot::MoveLeft),
    (Key::KeyD, Text::Right, Slot::MoveRight),
    (Key::KeyQ, Text::NextTarget, Slot::RB),
    (Key::KeyE, Text::Gather, Slot::South),
    (Key::KeyF, Text::Eat, Slot::West),
    (Key::Tab, Text::NextItem, Slot::LB),
    (Key::KeyT, Text::Give, Slot::North),
    (Key::KeyR, Text::Take, Slot::East),
    (Key::KeyB, Text::Board, Slot::Up),
    (Key::KeyX, Text::Axe, Slot::Right),
    (Key::KeyV, Text::Storehouse, Slot::Down),
    (Key::KeyG, Text::Hearth, Slot::Left),
    (Key::KeyN, Text::Cabin, Slot::LayerSouth),
    (Key::KeyU, Text::Wake, Slot::LayerEast),
    (Key::KeyJ, Text::Wait, Slot::RT),
    (Key::KeyC, Text::View, Slot::RS),
    (Key::KeyP, Text::Pause, Slot::View),
    (Key::KeyH, Text::Help, Slot::LS),
];

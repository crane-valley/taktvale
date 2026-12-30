use crate::{
    Key,
    player_services::{Bindings, Slot, Text},
};

pub(super) const BINDINGS: Bindings = &[
    (Key::W, Text::Forward, Slot::MoveUp),
    (Key::S, Text::Back, Slot::MoveDown),
    (Key::A, Text::Left, Slot::MoveLeft),
    (Key::D, Text::Right, Slot::MoveRight),
    (Key::Q, Text::NextTarget, Slot::RB),
    (Key::E, Text::Gather, Slot::South),
    (Key::F, Text::Eat, Slot::West),
    (Key::Tab, Text::NextItem, Slot::LB),
    (Key::T, Text::Give, Slot::North),
    (Key::R, Text::Take, Slot::East),
    (Key::B, Text::Board, Slot::Up),
    (Key::X, Text::Axe, Slot::Right),
    (Key::V, Text::Storehouse, Slot::Down),
    (Key::G, Text::Hearth, Slot::Left),
    (Key::N, Text::Cabin, Slot::LayerSouth),
    (Key::U, Text::Wake, Slot::LayerEast),
    (Key::J, Text::Wait, Slot::RT),
    (Key::C, Text::View, Slot::RS),
    (Key::P, Text::Pause, Slot::View),
    (Key::H, Text::Help, Slot::LS),
];

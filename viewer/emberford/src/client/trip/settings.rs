use crate::client::{
    Key,
    menu::{Bindings, Slot, Text},
};

pub const BINDINGS: Bindings = &[
    (Key::W, Text::Forward, Slot::MoveUp),
    (Key::S, Text::Back, Slot::MoveDown),
    (Key::A, Text::Left, Slot::MoveLeft),
    (Key::D, Text::Right, Slot::MoveRight),
    (Key::E, Text::Use, Slot::South),
    (Key::Q, Text::Eat, Slot::LB),
    (Key::J, Text::Light, Slot::West),
    (Key::K, Text::Heavy, Slot::North),
    (Key::ShiftLeft, Text::Dodge, Slot::East),
    (Key::Space, Text::Jump, Slot::RB),
    (Key::L, Text::Lock, Slot::LS),
    (Key::G, Text::Guide, Slot::Up),
    (Key::C, Text::View, Slot::RS),
    (Key::P, Text::Pause, Slot::View),
];

use crate::Key;
use crate::hud::Hud;
use crate::player_services::{Bindings, Canvas, Menu};

pub(super) const BINDINGS: Bindings = &[
    (Key::KeyW, "MOVE FORWARD"),
    (Key::KeyS, "MOVE BACK"),
    (Key::KeyA, "MOVE LEFT"),
    (Key::KeyD, "MOVE RIGHT"),
    (Key::KeyQ, "NEXT TARGET"),
    (Key::KeyE, "GATHER"),
    (Key::KeyF, "EAT"),
    (Key::Tab, "NEXT ITEM"),
    (Key::KeyT, "GIVE"),
    (Key::KeyR, "TAKE"),
    (Key::KeyB, "MAKE BOARD"),
    (Key::KeyX, "MAKE AXE"),
    (Key::KeyV, "STOREHOUSE"),
    (Key::KeyG, "HEARTH"),
    (Key::KeyN, "CABIN"),
    (Key::KeyU, "WAKE REGION"),
    (Key::KeyJ, "WAIT"),
    (Key::KeyC, "VIEW"),
    (Key::KeyP, "LOCAL PAUSE"),
    (Key::KeyH, "HELP"),
];

impl Canvas for Hud {
    fn fill(&mut self, [x, y, w, h]: [f32; 4], colour: u32, alpha: f32) {
        self.rect(x, y, w, h, colour, alpha);
    }
    fn label(&mut self, x: f32, y: f32, height: f32, text: &str, colour: u32) {
        self.text(x, y, height / 6., text, colour);
    }
}

pub(super) fn overlay(menu: &Menu) -> Vec<u8> {
    let mut hud = Hud::default();
    menu.draw(&mut hud);
    hud.0
}

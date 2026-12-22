//! Turn physical keys into recorded world-space commands. Keep short taps
//! until a simulation turn, even if the next paint is several turns away.
use taktvale_action::frontier::{Button, Input};
use winit::keyboard::KeyCode;

#[derive(Default)]
pub(super) struct Keys {
    held: Vec<KeyCode>,
    tap: Option<Button>,
    motion: Option<(i8, i8)>,
}

impl Keys {
    pub fn handle(&mut self, k: KeyCode, down: bool) -> bool {
        use KeyCode::*;
        let one = match k {
            ShiftLeft | ShiftRight => Some(Button::Dodge),
            Space => Some(Button::Jump),
            KeyJ => Some(Button::Light),
            KeyK => Some(Button::Heavy),
            KeyW | KeyA | KeyS | KeyD => None,
            _ => return false,
        };
        self.held.retain(|&code| code != k);
        if down {
            self.held.push(k);
            if let Some(b) = one {
                self.tap = Some(b)
            } else {
                self.motion = Some(self.direction())
            }
        }
        true
    }

    fn direction(&self) -> (i8, i8) {
        use KeyCode::*;
        let held = |key| i8::from(self.held.contains(&key));
        (held(KeyD) - held(KeyA), held(KeyS) - held(KeyW))
    }

    pub fn next(&mut self, azimuth: f32) -> Input {
        let (x, z) = self.motion.take().unwrap_or_else(|| self.direction());
        let (x, z) = rotate(x, z, azimuth);
        let button = self
            .tap
            .take()
            .or_else(|| {
                self.held.iter().rev().find_map(|key| match key {
                    KeyCode::KeyJ => Some(Button::Light),
                    KeyCode::KeyK => Some(Button::Heavy),
                    _ => None,
                })
            })
            .unwrap_or_default();
        Input { x, z, button }
    }
}

fn rotate(x: i8, z: i8, degrees: f32) -> (i8, i8) {
    const DIR: [(i8, i8); 8] = [
        (0, -1),
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
        (1, 0),
        (1, -1),
    ];
    let Some(k) = DIR.iter().position(|d| *d == (x, z)) else {
        return (0, 0);
    };
    let angle = (degrees / 45.).round() as i32;
    DIR[(k as i32 + angle).rem_euclid(8) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;
    #[test]
    fn turn_keys_relative_to_orbit_and_retain_only_one_edge() {
        let mut keys = Keys::default();
        keys.handle(KeyW, true);
        keys.handle(KeyW, false);
        assert_eq!(
            keys.next(90.),
            Input {
                x: -1,
                z: 0,
                button: Button::Wait
            }
        );
        assert_eq!(keys.next(90.), Input::default());
        keys.handle(KeyS, true);
        keys.handle(KeyD, true);
        keys.handle(KeyK, true);
        keys.handle(ShiftRight, true);
        keys.handle(ShiftRight, false);
        assert_eq!(
            keys.next(-45.),
            Input {
                x: 0,
                z: 1,
                button: Button::Dodge
            }
        );
        assert_eq!(keys.next(-45.).button, Button::Heavy);
        keys.handle(KeyK, false);
        keys.handle(Space, true);
        assert_eq!(keys.next(0.).button, Button::Jump);
        assert_eq!(keys.next(0.).button, Button::Wait);
        assert_eq!(rotate(0, -1, 0.), (0, -1));
        assert_eq!(rotate(0, -1, 45.), (-1, -1));
        assert_eq!(rotate(0, -1, 180.), (0, 1));
        assert_eq!(rotate(1, 0, -90.), (0, 1));
    }
}

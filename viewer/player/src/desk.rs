use crate::{
    Key,
    look::Look,
    math::{Camera, V, View},
    menu::Menu,
    mesh::Mode,
};
use taktvale_client::shell::input::Keys;

#[derive(Default)]
pub struct Controls {
    pub keys: Keys,
    pub drag: bool,
}

impl Controls {
    fn axis(&self, plus: [Key; 2], minus: [Key; 2]) -> f32 {
        let any = |keys: [Key; 2]| f32::from(u8::from(keys.iter().any(|&k| self.keys.has(k))));
        any(plus) - any(minus)
    }
    pub fn steps(&self, camera: Camera) -> [i8; 2] {
        if camera.view == View::Free {
            return [0; 2];
        }
        let x = self.axis([Key::D, Key::ArrowRight], [Key::A, Key::ArrowLeft]);
        let z = self.axis([Key::S, Key::ArrowDown], [Key::W, Key::ArrowUp]);
        let dir = V(x, 0., z);
        let local = if camera.view == View::Orbit {
            dir.unit().offset(camera.azimuth)
        } else {
            dir
        };
        [local.0, local.2].map(|v| {
            if v.abs() < 0.382684 {
                0
            } else {
                v.signum() as i8
            }
        })
    }
}

pub struct Desk {
    pub menu: Menu,
    pub controls: Controls,
    pub camera: Camera,
    pub look: Look,
    pub mode: Mode,
    pub hide: bool,
    pub paused: bool,
}

impl Desk {
    pub fn new(menu: Menu, camera: Camera, look: Look) -> Self {
        Self {
            menu,
            controls: Controls::default(),
            camera,
            look,
            mode: Mode::Colour,
            hide: false,
            paused: false,
        }
    }

    pub fn blur(&mut self) {
        self.controls = Controls::default();
        self.menu.blur()
    }

    pub fn button(&mut self, key: Key) -> bool {
        let toggle = |mode: &mut Mode, wanted| {
            *mode = if *mode == wanted {
                Mode::Colour
            } else {
                wanted
            }
        };
        match key {
            Key::F1 => self.hide = !self.hide,
            Key::F2 => toggle(&mut self.mode, Mode::Depth),
            Key::F3 => toggle(&mut self.mode, Mode::Contact),
            Key::F5 => self.look.light = (self.look.light + 1) % 3,
            Key::F6 => self.look.fill = !self.look.fill,
            Key::F11 => {
                self.look.fps = match self.look.fps {
                    Some(30) => Some(60),
                    Some(60) => Some(120),
                    Some(120) => None,
                    _ => Some(30),
                }
            }
            Key::C => {
                self.camera.view = if self.camera.view == View::Orbit {
                    View::Fixed
                } else {
                    View::Orbit
                }
            }
            _ => return false,
        }
        true
    }
}

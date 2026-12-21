#[cfg(not(fir_creek_standalone))]
use crate::math::{Camera, V, View};
use std::collections::BTreeSet;
#[cfg(not(fir_creek_standalone))]
use taktvale_action::space3::Input;
use winit::keyboard::KeyCode as Key;
pub(crate) struct Controls {
    pub(crate) keys: BTreeSet<Key>,
    pub(crate) jump: bool,
    pub(crate) drag: bool,
    pub(crate) cursor: Option<(f64, f64)>,
}
impl Controls {
    pub(crate) fn empty() -> Self {
        Self {
            keys: BTreeSet::new(),
            jump: false,
            drag: false,
            cursor: None,
        }
    }
    pub(crate) fn axis(&self, plus: Key, minus: Key) -> i8 {
        i8::from(self.keys.contains(&plus)) - i8::from(self.keys.contains(&minus))
    }
    pub(crate) fn axes(&self) -> (i8, i8) {
        let x = self.axis(Key::KeyD, Key::KeyA) + self.axis(Key::ArrowRight, Key::ArrowLeft);
        let z = self.axis(Key::KeyS, Key::KeyW) + self.axis(Key::ArrowDown, Key::ArrowUp);
        (x.clamp(-1, 1), z.clamp(-1, 1))
    }
    #[cfg(not(fir_creek_standalone))]
    pub(crate) fn input(&mut self, camera: Camera) -> Input {
        let jump = std::mem::take(&mut self.jump);
        if camera.view == View::Free {
            return Input::default();
        }
        let (x, z) = self.axes();
        let dir = V(x as f32, 0., z as f32);
        let local = if camera.view == View::Orbit {
            dir.unit().offset(camera.azimuth)
        } else {
            dir
        };
        let quantize = |v: f32| {
            if v.abs() < 0.382684 {
                0
            } else {
                v.signum() as i8
            }
        };
        Input {
            x: quantize(local.0),
            z: quantize(local.2),
            jump,
        }
    }
}

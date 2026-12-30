use crate::{
    Key,
    math::{Camera, V, View},
};
use taktvale_action::space3::Input;
use taktvale_client::shell::input::Keys;

#[derive(Default)]
pub(crate) struct Controls {
    pub(crate) keys: Keys,
    pub(crate) drag: bool,
}
impl Controls {
    fn axis(&self, plus: [Key; 2], minus: [Key; 2]) -> f32 {
        let any = |keys: [Key; 2]| f32::from(u8::from(keys.iter().any(|&k| self.keys.has(k))));
        any(plus) - any(minus)
    }
    pub(crate) fn input(&self, camera: Camera) -> Input {
        if camera.view == View::Free {
            return Input::default();
        }
        let x = self.axis([Key::D, Key::ArrowRight], [Key::A, Key::ArrowLeft]);
        let z = self.axis([Key::S, Key::ArrowDown], [Key::W, Key::ArrowUp]);
        let dir = V(x, 0., z);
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
            jump: false,
        }
    }
}

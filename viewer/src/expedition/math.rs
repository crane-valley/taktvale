pub use crate::vector::*;
use serde_json::{Value, json};
#[cfg(any(test, not(fir_creek_standalone)))]
use taktvale_action::space3::{METRE, Point};

impl V {
    pub fn rgb(hex: u32) -> Self {
        V(
            (hex >> 16) as f32,
            ((hex >> 8) & 255) as f32,
            (hex & 255) as f32,
        ) * (1. / 255.)
    }
    pub fn offset(self, yaw: f32) -> Self {
        let (s, c) = yaw.sin_cos();
        V(c * self.0 + s * self.2, self.1, -s * self.0 + c * self.2)
    }
}
#[cfg(any(test, not(fir_creek_standalone)))]
pub fn metres(p: Point, origin: Point) -> V {
    let [x, y, z] = std::array::from_fn(|i| (p[i] - origin[i]) as f32 / METRE as f32);
    V(x, y, z)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Fixed,
    Orbit,
    Free,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub view: View,
    pub azimuth: f32,
    pub pitch: f32,
    pub radius: f32,
    pub eye: V,
}

#[derive(Clone, Copy)]
pub struct Lens {
    pub eye: V,
    pub right: V,
    pub up: V,
    pub forward: V,
    pub aspect: f32,
    pub focal: f32,
}
impl Camera {
    pub fn new(view: View) -> Self {
        Self {
            view,
            azimuth: 0.29,
            pitch: 0.34,
            radius: 7.8,
            eye: V(4., 6., 12.),
        }
    }
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.azimuth = (self.azimuth + dx).rem_euclid(std::f32::consts::TAU);
        self.pitch =
            (self.pitch + dy).clamp(if self.view == View::Free { -1.42 } else { 0.08 }, 1.43);
    }

    pub fn lens(self, feet: V, centre: V, aspect: f32) -> Lens {
        let (eye, forward, focal) = if self.view == View::Fixed {
            let offset = V(10., 23., 28.);
            (centre + offset, -offset.unit(), 1.84)
        } else {
            let (s, c) = self.pitch.sin_cos();
            let away = V(0., s, c).offset(self.azimuth);
            let eye = if self.view == View::Free {
                self.eye
            } else {
                feet + Y * 1.15 + away * self.radius
            };
            (eye, -away, 1.85)
        };
        let right = forward.cross(Y).unit();
        let up = right.cross(forward).unit();
        Lens {
            eye,
            forward,
            right,
            up,
            focal,
            aspect,
        }
    }
}

impl Lens {
    pub const NEAR: f32 = 0.06;
    pub const FAR: f32 = 320.;
    pub fn record(self) -> Value {
        json!({"eye":self.eye.array(),"right":self.right.array(),"up":self.up.array(),
            "forward":self.forward.array(),"focal":self.focal,"aspect":self.aspect,
            "near":Self::NEAR,"far":Self::FAR})
    }
    pub fn project(self, p: V) -> Option<(f32, f32)> {
        let d = p - self.eye;
        let z = d.dot(self.forward);
        if z < Self::NEAR || z > Self::FAR {
            return None;
        }
        let x = d.dot(self.right) * self.focal / (z * self.aspect);
        let y = d.dot(self.up) * self.focal / z;
        Some(((x + 1.) * 0.5, (1. - y) * 0.5))
    }
}
#[cfg(any(test, not(fir_creek_standalone)))]
impl Lens {
    pub fn avoid(
        mut self,
        camera: Camera,
        feet: V,
        origin: Point,
        solids: &[taktvale_action::space3::Solid],
    ) -> Self {
        if camera.view != View::Orbit {
            return self;
        }
        let pivot = feet + Y * 1.15;
        let backwards = -self.forward;
        let mut distance = camera.radius;
        for b in solids {
            if let Some(entry) = intercept(
                pivot,
                backwards,
                metres(b.min, origin),
                metres(b.max, origin),
            ) {
                distance = distance.min((entry - 0.14).max(0.14));
            }
        }
        self.eye = pivot + backwards * distance;
        self
    }
}

pub(crate) fn intercept(start: V, dir: V, lo: V, hi: V) -> Option<f32> {
    let mut entry = 0.0f32;
    let mut exit = f32::INFINITY;
    for i in 0..3 {
        let s = start.array()[i];
        let d = dir.array()[i];
        let a = lo.array()[i] - 0.07;
        let b = hi.array()[i] + 0.07;
        if d.abs() < 1e-6 {
            if !(a..=b).contains(&s) {
                return None;
            }
        } else {
            let x = (a - s) / d;
            let y = (b - s) / d;
            entry = entry.max(x.min(y));
            exit = exit.min(x.max(y));
            if exit < entry {
                return None;
            }
        }
    }
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_orbit_shortens_its_arm_when_blocked() {
        let mut camera = Camera::new(View::Orbit);
        camera.azimuth = 0.;
        let feet = V::default();
        let wall = taktvale_action::space3::Solid {
            id: 1,
            min: [-4096, 0, 8192],
            max: [4096, 16384, 12288],
        };
        let l = camera.lens(feet, feet, 1.);
        let n = l.avoid(camera, feet, [0; 3], std::slice::from_ref(&wall));
        assert!(n.eye.2 > 1.5 && n.eye.2 < 2.);
        assert_eq!(l.forward, n.forward);
        camera.azimuth = std::f32::consts::PI;
        for view in [View::Orbit, View::Free, View::Fixed] {
            camera.view = view;
            let l = camera.lens(feet, feet, 1.);
            assert_eq!(
                l.eye,
                l.avoid(camera, feet, [0; 3], std::slice::from_ref(&wall))
                    .eye
            );
        }
    }
}

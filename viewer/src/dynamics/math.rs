//! Metres and radians in an actor-sized frame. Quaternions rotate local axes into that frame.
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3(pub f64, pub f64, pub f64);

impl Vec3 {
    pub const X: Self = Self(1., 0., 0.);
    pub const Y: Self = Self(0., 1., 0.);
    pub const Z: Self = Self(0., 0., 1.);
    pub const ZERO: Self = Self(0., 0., 0.);

    pub fn dot(self, b: Self) -> f64 {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }

    pub fn cross(self, b: Self) -> Self {
        Self(
            self.1 * b.2 - self.2 * b.1,
            self.2 * b.0 - self.0 * b.2,
            self.0 * b.1 - self.1 * b.0,
        )
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn unit(self) -> Self {
        self * (1. / self.length().max(1e-14))
    }

    pub(super) fn limit(self, max: f64) -> Self {
        let sq = self.dot(self);
        if sq > max * max {
            self * (max / sq.sqrt())
        } else {
            self
        }
    }

    pub(super) fn scale(self, b: Self) -> Self {
        Self(self.0 * b.0, self.1 * b.1, self.2 * b.2)
    }

    pub(super) fn clamp(self, min: Self, max: Self) -> Self {
        Self(
            self.0.clamp(min.0, max.0),
            self.1.clamp(min.1, max.1),
            self.2.clamp(min.2, max.2),
        )
    }

    pub fn array(self) -> [f64; 3] {
        [self.0, self.1, self.2]
    }
}

impl From<[f64; 3]> for Vec3 {
    fn from([x, y, z]: [f64; 3]) -> Self {
        Self(x, y, z)
    }
}
impl Add for Vec3 {
    type Output = Self;
    fn add(self, b: Self) -> Self {
        Self(self.0 + b.0, self.1 + b.1, self.2 + b.2)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, b: Self) -> Self {
        self + -b
    }
}
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0, -self.1, -self.2)
    }
}
impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self(self.0 * s, self.1 * s, self.2 * s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spin {
    v: Vec3,
    w: f64,
}

impl Default for Spin {
    fn default() -> Self {
        Self {
            v: Vec3::ZERO,
            w: 1.,
        }
    }
}

impl Spin {
    pub(super) fn quaternion(v: Vec3, w: f64) -> Self {
        let scale = (v.dot(v) + w * w).sqrt().recip().copysign(w);
        Self {
            v: v * scale,
            w: w * scale,
        }
    }

    /// Fit a right-handed orthonormal frame even when the animated limb stretches.
    pub fn axes(x: Vec3, y: Vec3) -> Option<Self> {
        let y = y.unit();
        let z = x.cross(y).unit();
        if !(0.999..=1.001).contains(&z.dot(z)) || !(0.999..=1.001).contains(&y.dot(y)) {
            return None;
        }
        let x = y.cross(z);
        let t = x.0 + y.1 + z.2;
        Some(if t > 0. {
            Self::quaternion(Vec3(y.2 - z.1, z.0 - x.2, x.1 - y.0), 1. + t)
        } else if x.0 >= y.1 && x.0 >= z.2 {
            Self::quaternion(Vec3(1. + x.0 - y.1 - z.2, y.0 + x.1, z.0 + x.2), y.2 - z.1)
        } else if y.1 >= z.2 {
            Self::quaternion(Vec3(x.1 + y.0, 1. - x.0 + y.1 - z.2, z.1 + y.2), z.0 - x.2)
        } else {
            Self::quaternion(Vec3(x.2 + z.0, y.2 + z.1, 1. - x.0 - y.1 + z.2), x.1 - y.0)
        })
    }

    pub fn inverse(self) -> Self {
        Self {
            v: -self.v,
            w: self.w,
        }
    }

    pub fn apply(self, p: Vec3) -> Vec3 {
        let t = self.v.cross(p) * 2.;
        p + t * self.w + self.v.cross(t)
    }

    pub fn from_turn(angle: Vec3) -> Self {
        let len = angle.length();
        if len < 1e-6 {
            return Self::quaternion(angle * 0.5, 1.);
        }
        let (s, c) = (0.5 * len).sin_cos();
        Self::quaternion(angle * (s / len), c)
    }

    /// Shortest signed rotation vector.
    pub fn turn(self) -> Vec3 {
        let n = self.v.length();
        if n < 1e-7 {
            self.v * 2.
        } else {
            self.v * (2. * n.atan2(self.w) / n)
        }
    }
}

impl Mul for Spin {
    type Output = Self;
    fn mul(self, b: Self) -> Self {
        Self::quaternion(
            self.v * b.w + b.v * self.w + self.v.cross(b.v),
            self.w * b.w - self.v.dot(b.v),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub at: Vec3,
    pub rotation: Spin,
}

impl Frame {
    pub fn point(self, p: Vec3) -> Vec3 {
        self.at + self.rotation.apply(p)
    }

    pub fn local(self, p: Vec3) -> Vec3 {
        self.rotation.inverse().apply(p - self.at)
    }

    pub(super) fn mix(self, b: Self, t: f64) -> Self {
        let delta = (b.rotation * self.rotation.inverse()).turn();
        Self {
            at: self.at + (b.at - self.at) * t,
            rotation: Spin::from_turn(delta * t) * self.rotation,
        }
    }

    pub(super) fn valid(self) -> bool {
        self.at.dot(self.at) <= 1e8 && self.rotation.w.is_finite()
    }
}

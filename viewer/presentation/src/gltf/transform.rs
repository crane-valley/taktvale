//! Column transforms in right-handed, Y-up glTF space.
use super::V;
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: [f32; 3],
    /// Unit quaternion in x, y, z, w order.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        }
    }
}

pub(super) fn vector([x, y, z]: [f32; 3]) -> V {
    V(x, y, z)
}

impl Transform {
    pub fn affine(self) -> Result<Affine> {
        let [x, y, z, w] = unit(self.rotation)?;
        let [a, b, c] = self.scale;
        Affine([
            V(
                1. - 2. * (y * y + z * z),
                2. * (x * y + z * w),
                2. * (x * z - y * w),
            ) * a,
            V(
                2. * (x * y - z * w),
                1. - 2. * (x * x + z * z),
                2. * (y * z + x * w),
            ) * b,
            V(
                2. * (x * z + y * w),
                2. * (y * z - x * w),
                1. - 2. * (x * x + y * y),
            ) * c,
            vector(self.translation),
        ])
        .checked()
    }
}

pub(super) fn dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn unit(q: [f32; 4]) -> Result<[f32; 4]> {
    let len = dot(q, q).sqrt();
    ensure!((len - 1.).abs() <= 0.001, "Expected a unit quaternion");
    Ok(q.map(|v| v / len))
}

/// A placed frame with three basis vectors and an origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub(super) [V; 4]);

impl Affine {
    pub(super) const IDENTITY: Self = Self([
        crate::math::X,
        crate::math::Y,
        crate::math::Z,
        V(0., 0., 0.),
    ]);

    pub(super) fn from_matrix(m: [f32; 16]) -> Result<Self> {
        ensure!(
            [m[3], m[7], m[11], m[15]] == [0., 0., 0., 1.],
            "Non-affine matrix"
        );
        Self(std::array::from_fn(|i| {
            V(m[4 * i], m[4 * i + 1], m[4 * i + 2])
        }))
        .checked()
    }

    pub fn direction(self, v: V) -> V {
        self.0[0] * v.0 + self.0[1] * v.1 + self.0[2] * v.2
    }

    pub fn point(self, v: V) -> V {
        self.direction(v) + self.0[3]
    }

    pub fn origin(self) -> V {
        self.0[3]
    }

    pub(super) fn compose(self, b: Self) -> Result<Self> {
        let [x, y, z, t] = b.0;
        Self([
            self.direction(x),
            self.direction(y),
            self.direction(z),
            self.point(t),
        ])
        .checked()
    }

    fn checked(self) -> Result<Self> {
        let [x, y, z, _] = self.0;
        let det = x.dot(y.cross(z));
        ensure!(
            self.0
                .iter()
                .all(|v| v.array().iter().all(|n| n.is_finite()))
                && det.is_finite()
                && det != 0.,
            "Invalid or singular transform"
        );
        Ok(self)
    }

    /// Apply the inverse transpose of the blended linear part, including reflections.
    pub(super) fn normal(self, n: V, strongest: Self) -> Result<(V, bool)> {
        let [mut x, mut y, mut z, _] = self.0;
        let mut yz = y.cross(z);
        let mut det = x.dot(yz);
        // Opposing rotations can collapse a blend to within rounding error.
        // Compare volumes in the same placed frame, including the model scale.
        let [a, b, c, _] = strongest.0;
        if det.abs() <= (8. * f32::EPSILON) * a.dot(b.cross(c)).abs() {
            [x, y, z, _] = strongest.0;
            yz = y.cross(z);
            det = x.dot(yz);
        }
        let v = yz * n.0 + z.cross(x) * n.1 + x.cross(y) * n.2;
        let len = v.length();
        ensure!(
            det.is_finite() && det != 0. && len.is_normal(),
            "Degenerate skinned normal"
        );
        Ok((v * (det.signum() / len), det < 0.))
    }
}

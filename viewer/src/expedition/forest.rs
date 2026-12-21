//! A tile keeps roots and stable orientation. The viewer shares crowns and undergrowth across tiles.
use crate::{grove::bough, math::*, mesh::Mesh};
mod shapes;

pub const BUDGET: usize = 5 * 1024 * 1024;
pub const LIMIT: usize = 32 * 1024;
pub const STRIDE: usize = 32;
pub const LEVELS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Fir,
    Maple,
    Tussock,
    Reed,
    Star,
    Lupine,
    Fern,
}
pub const FORMS: [Form; 7] = [
    Form::Fir,
    Form::Maple,
    Form::Tussock,
    Form::Reed,
    Form::Star,
    Form::Lupine,
    Form::Fern,
];
pub const COUNT: usize = FORMS.len() * LEVELS;
impl Form {
    fn tree(self) -> bool {
        matches!(self, Self::Fir | Self::Maple)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plant {
    form: Form,
    pub at: V,
    h: f32,
    width: f32,
    sin: f32,
    cos: f32,
    tint: [u8; 4],
}
pub fn spine(form: Form, u: f32) -> V {
    let lean = if form == Form::Fir { 0.039 } else { 0.075 };
    V(lean * u, u, lean * 0.44 * (u * 5.).sin())
}
impl Plant {
    pub fn new(form: Form, at: V, h: f32, width: f32, yaw: f32, tint: u32) -> Self {
        let (sin, cos) = yaw.sin_cos();
        Self {
            form,
            at,
            h,
            width,
            sin,
            cos,
            tint: [(tint >> 16) as u8, (tint >> 8) as u8, tint as u8, 255],
        }
    }
    fn world(self, p: V) -> V {
        self.at
            + V(
                (p.0 * self.cos + p.2 * self.sin) * self.width,
                p.1 * self.h,
                (p.2 * self.cos - p.0 * self.sin) * self.width,
            )
    }
    pub fn plant(self, m: &mut Mesh) {
        if self.form.tree() {
            let fir = self.form == Form::Fir;
            let stem = |t, r| (self.world(spine(self.form, t)), self.h * r);
            bough(
                m,
                &[
                    stem(-0.068, 0.044),
                    stem(0.043, 0.03),
                    stem(0.36, 0.018),
                    stem(0.68, 0.010),
                    stem(0.984, 0.002),
                ],
                7,
                if fir { 0x875134 } else { 0xcaa075 },
            );
        }
        m.plants.push(self);
    }
    pub fn crown(self) -> Option<(V, V)> {
        match self.form {
            Form::Fir => Some((
                self.world(spine(self.form, 0.46)),
                V(self.width * 0.21, self.h * 0.37, self.width * 0.21),
            )),
            Form::Maple => Some((
                self.world(spine(self.form, 0.69)),
                V(self.width * 0.32, self.h * 0.25, self.width * 0.32),
            )),
            _ => None,
        }
    }
    pub fn sphere(self) -> (V, f32) {
        (
            self.at + Y * self.h * 0.5,
            if self.form.tree() {
                self.h * 0.63 + self.width * 0.37
            } else {
                self.h * 0.95 + self.width * 1.24 + 0.08
            },
        )
    }
    pub fn model(self, eye: V, focal: f32, lean: bool) -> usize {
        let scale = if self.form.tree() { 1. } else { 10. };
        let d = self.at + Y * (self.h * 0.52) - eye;
        let jitter = 1. + self.sin * 0.079;
        let size = self.h * focal * scale * jitter * if lean { 0.50 } else { 1. };
        let lod = if size * size > d.dot(d) * 0.68 * 0.68 {
            2
        } else if size * size > d.dot(d) * 0.258 * 0.258 {
            1
        } else {
            0
        };
        self.form as usize * LEVELS + lod
    }
    pub fn packed(self) -> [u8; STRIDE] {
        let mut dst = [0; STRIDE];
        let wind = if self.form.tree() {
            self.h * 0.009
        } else {
            self.h.min(0.45) * 0.24
        };
        let v = [
            self.at.0,
            self.at.1,
            self.at.2,
            self.h,
            self.sin * self.width,
            self.cos * self.width,
            wind,
        ]
        .map(f32::to_ne_bytes);
        dst[..28].copy_from_slice(v.as_flattened());
        dst[28..].copy_from_slice(&self.tint);
        dst
    }
}

pub fn library() -> (Vec<u8>, [std::ops::Range<u32>; COUNT]) {
    let mut m = Mesh::default();
    let spans = std::array::from_fn(|i| {
        let start = m.count();
        shapes::build(&mut m, FORMS[i / LEVELS], i % LEVELS);
        start..m.count()
    });
    (m.data, spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_silhouette_is_finite_and_fits_the_permanent_reserve() {
        let (data, spans) = library();
        assert!(data.len() + LIMIT * (STRIDE + 4) <= BUDGET);
        assert_eq!(data.len() % 120, 0);
        for (i, s) in spans.iter().enumerate() {
            assert!(!s.is_empty() && s.len() % 3 == 0);
            if i % LEVELS != 0 {
                assert!(s.len() >= spans[i - 1].len());
            }
            for v in data[s.start as usize * 40..s.end as usize * 40]
                .as_chunks::<40>()
                .0
            {
                let c = |j: usize| f32::from_ne_bytes(v[j * 4..j * 4 + 4].try_into().unwrap());
                assert!((0..10).all(|j| c(j).is_finite()));
                for aspect in [0.55, 1.38, 2.63] {
                    let plant =
                        Plant::new(FORMS[i / LEVELS], V::default(), 1., aspect, 0.96, 0xffffff);
                    let (p, r) = plant.sphere();
                    let q = plant.world(V(c(0), c(1), c(2)));
                    let wind = if plant.form.tree() { 0.017 } else { 0.19 };
                    assert!(
                        (q - p).length() + wind <= r,
                        "shape {i} point {q:?} is not covered by {r}"
                    );
                }
            }
        }
    }
    #[test]
    fn camera_and_quality_only_select_the_model() {
        for form in FORMS {
            let t = Plant::new(form, X * 27. + Y * 132., 1., 0.82, 0.91, 0x71cb46);
            let mut last = 2;
            for d in [0.25, 1., 3., 12., 34., 96., 120.] {
                let eye = t.at + Y * 0.5 + Z * d;
                let k = t.model(eye, 1.86, false);
                assert_eq!(k / LEVELS, form as usize);
                assert!(k % LEVELS <= last);
                if d == 0.25 {
                    assert_eq!(k % LEVELS, 2);
                }
                assert!(t.model(eye, 1.86, true) <= k);
                last = k % LEVELS;
            }
            assert_eq!(last, 0);
            assert_eq!(t.world(V::default()), t.at);
            let bytes = t.packed();
            assert_eq!(&bytes[4..8], &132.0f32.to_ne_bytes());
            assert_eq!(&bytes[28..], &[0x71, 0xcb, 0x46, 255]);
        }
    }
}

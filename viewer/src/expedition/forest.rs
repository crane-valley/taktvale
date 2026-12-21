//! A tile keeps roots and stable orientation. The viewer shares crowns and undergrowth across tiles.
use crate::{grove::bough, math::*, mesh::Mesh};
pub(crate) mod leaves;
mod shapes;
pub mod trees;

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
const VARIANT: usize = 7;
pub const FORMS: [Form; 9] = [
    Form::Fir,
    Form::Maple,
    Form::Tussock,
    Form::Reed,
    Form::Star,
    Form::Lupine,
    Form::Fern,
    Form::Fir,
    Form::Maple,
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
            let s = trees::get().species(self.form);
            let stem = s.stem().map(|(p, r)| (self.world(p), r * self.h));
            bough(m, &stem, 7, s.wood());
        }
        m.plants.push(self);
    }
    pub fn crown(self) -> Option<(V, V)> {
        if !self.form.tree() {
            return None;
        }
        let (at, r) = trees::get().species(self.form).clearance(self.form);
        Some((
            self.world(at),
            V(r.0 * self.width, r.1 * self.h, r.2 * self.width),
        ))
    }
    pub fn sphere(self, radii: &[f32; 2]) -> (V, f32) {
        (
            self.at + Y * self.h * 0.5,
            if self.form.tree() {
                radii[self.form as usize] * self.h.max(self.width)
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
        let alternate = if self.form.tree() && self.sin < 0. {
            VARIANT
        } else {
            0
        };
        (self.form as usize + alternate) * LEVELS + lod
    }
    pub fn packed(self) -> [u8; STRIDE] {
        let mut dst = [0; STRIDE];
        let wind = if self.form.tree() {
            self.h * 0.023 * trees::get().species(self.form).wind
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

pub struct Library {
    pub radii: [f32; 2],
    pub data: Vec<u8>,
    pub spans: [std::ops::Range<u32>; COUNT],
    pub joints: Vec<[u8; trees::skeleton::STRIDE]>,
}
impl Library {
    pub fn bake(profile: &trees::Profile) -> anyhow::Result<Self> {
        let mut m = Mesh::default();
        let mut radii = [0.57f32; 2];
        let mut spans = std::array::from_fn(|_| 0..0);
        let mut joints = vec![[0; trees::skeleton::STRIDE]];
        for (group, form) in FORMS.into_iter().enumerate() {
            let branch = form.tree().then(|| {
                let s = profile.species(form);
                let crown = trees::skeleton::Crown::new(s, form, usize::from(group >= VARIANT));
                let id = crown.append(&mut joints);
                (s, crown, id)
            });
            anyhow::ensure!(
                joints.len() <= trees::skeleton::SLOTS,
                "Too many tree joints"
            );
            for lod in 0..LEVELS {
                let start = m.count();
                if let Some((s, c, id)) = &branch {
                    shapes::crown(&mut m, form, s, c, *id, lod);
                    let radius = &mut radii[form as usize];
                    for v in m.data[start as usize * 40..].as_chunks::<40>().0 {
                        let read = |i: usize| f32::from_ne_bytes(v[i..i + 4].try_into().unwrap());
                        let p = V(read(0), read(4) - 0.5, read(8));
                        anyhow::ensure!(p.dot(p).is_finite(), "Invalid crown vertex");
                        *radius = radius.max(p.length());
                    }
                } else {
                    shapes::meadow(&mut m, form, lod);
                }
                spans[group * LEVELS + lod] = start..m.count();
            }
        }
        // Restoring the original radius can double the initial deflection.
        // 2 * 0.023 * 1.32 (field) * 1.54 (branch gain) fits within 0.10.
        for form in [Form::Fir, Form::Maple] {
            radii[form as usize] += 0.10 * profile.species(form).wind;
        }
        let lib = Self {
            data: m.data,
            spans,
            joints,
            radii,
        };
        anyhow::ensure!(
            lib.bytes() <= BUDGET,
            "Tree library needs {} bytes, reduce levels, spokes or forks to fit {BUDGET}",
            lib.bytes()
        );
        Ok(lib)
    }
    pub fn bytes(&self) -> usize {
        leaves::BYTES
            + self.data.len()
            + self.joints.len() * trees::skeleton::STRIDE
            + LIMIT * (STRIDE + 4)
    }
    pub fn stats(&self) -> serde_json::Value {
        let counts = |group: usize| {
            self.spans[group * LEVELS..(group + 1) * LEVELS]
                .iter()
                .map(|r| r.len() / 3)
                .collect::<Vec<_>>()
        };
        serde_json::json!({"atlas_bytes":leaves::BYTES,"buffer_bytes":self.bytes(),"budget":BUDGET,"joint_count":self.joints.len()-1,"triangles":{
            "fir":[counts(0),counts(VARIANT)],"maple":[counts(1),counts(VARIANT+1)]}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_silhouette_is_finite_and_fits_the_permanent_reserve() {
        let Library {
            data, spans, radii, ..
        } = Library::bake(trees::get()).unwrap();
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
                    let (p, r) = plant.sphere(&radii);
                    let q = plant.world(V(c(0), c(1), c(2)));
                    let wind = if plant.form.tree() { 0.049 } else { 0.19 };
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

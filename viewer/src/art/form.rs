pub use crate::vector::*;
use serde_json::{Value, json};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq)]
pub struct Paint(pub u32, pub u8, pub u8);
pub const BRASS: Paint = Paint(0xe6a343, 6, 0);
pub const EDGE: Paint = Paint(0xffdc85, 6, 0);
pub const INK: Paint = Paint(0x132339, 19, 0);
pub const DARK: Paint = Paint(0x422134, 22, 0);
pub const LINEN: Paint = Paint(0xffdf9f, 23, 0);
pub const SILK: Paint = Paint(0xffffff, 23, 1);
pub const WINE: Paint = Paint(0xb27380, 23, 1);
pub const LACQUER: Paint = Paint(0xffffff, 19, 1);
pub const GEM: Paint = Paint(0xffffff, 3, 2);
pub const BRIGHT: Paint = Paint(0xfff1bd, 3, 0);
pub const JADE: Paint = Paint(0x4db7a3, 19, 0);
pub const NAVY: Paint = Paint(0x1f3a53, 23, 0);

#[derive(Default)]
pub struct Draft(Vec<Piece>);

struct Piece {
    name: &'static str,
    at: V,
    axes: [V; 3],
    form: Form,
}

impl Draft {
    pub fn start(&mut self, name: &'static str, p: V, axes: [V; 3]) -> &mut Form {
        self.0.push(Piece {
            name,
            at: p,
            axes,
            form: Form::default(),
        });
        &mut self.0.last_mut().unwrap().form
    }
    pub fn json(&self) -> anyhow::Result<Vec<u8>> {
        let parts = self
            .0
            .iter()
            .map(|part| {
                let m = &part.form;
                let mats = m
                    .paints
                    .iter()
                    .map(|&Paint(rgb, k, slot)| [rgb, u32::from(k), u32::from(slot)])
                    .collect::<Vec<_>>();
                json!({"name":part.name,"origin":part.at.array(),"axes":part.axes.map(V::array),
                "points":m.points,"faces":m.faces,"materials":mats})
            })
            .collect::<Vec<_>>();
        Ok(serde_json::to_vec(&json!({"version":1,"parts":parts}))?)
    }
}

#[derive(Default)]
pub struct Form {
    points: Vec<[f32; 4]>,
    faces: Vec<Value>,
    paints: Vec<Paint>,
}

impl Form {
    pub fn mark(&self) -> usize {
        self.points.len()
    }
    pub fn bend(&mut self, start: usize, f: impl Fn(V) -> f32) {
        for [x, y, z, w] in &mut self.points[start..] {
            *w = f(V(*x, *y, *z)).clamp(0., 1.);
        }
    }
    fn push(&mut self, p: V) {
        self.points.push([p.0, p.1, p.2, 0.]);
    }
    fn face(&mut self, idx: &[usize], colour: Paint, smooth: bool) {
        let i = match self.paints.iter().position(|c| *c == colour) {
            Some(i) => i,
            None => {
                self.paints.push(colour);
                self.paints.len() - 1
            }
        };
        self.faces.push(json!([i, smooth, idx]));
    }
    pub fn sheet(&mut self, cuts: [usize; 2], at: impl Fn(f32, f32) -> V, c: Paint) {
        let [u, v] = cuts;
        let start = self.mark();
        for j in 0..=v {
            for i in 0..=u {
                self.push(at(i as f32 / u as f32, j as f32 / v as f32));
                if i > 0 && j > 0 {
                    let k = start + j * (u + 1) + i;
                    self.face(&[k - u - 2, k - u - 1, k, k - 1], c, true);
                }
            }
        }
    }
    pub fn rings(
        &mut self,
        segments: usize,
        samples: usize,
        at: impl Fn(usize, f32) -> V,
        c: Paint,
        smooth: bool,
    ) {
        let start = self.mark();
        for j in 0..samples {
            for i in 0..segments {
                self.push(at(j, TAU * i as f32 / segments as f32));
            }
            if j == 0 {
                continue;
            }
            for i in 0..segments {
                let a = start + (j - 1) * segments + i;
                let b = start + (j - 1) * segments + (i + 1) % segments;
                self.face(&[a, a + segments, b + segments, b], c, smooth);
            }
        }
        self.face(&(start..start + segments).collect::<Vec<_>>(), c, false);
        let end = self.mark();
        self.face(&(end - segments..end).rev().collect::<Vec<_>>(), c, false);
    }
    pub fn lathe(&mut self, center: V, levels: &[(f32, f32, f32)], edges: usize, c: Paint) {
        self.rings(
            edges,
            levels.len(),
            |i, t| {
                let (h, x, z) = levels[i];
                center + V(x * t.cos(), h, z * t.sin())
            },
            c,
            true,
        );
    }
    pub fn ball(&mut self, p: V, r: V, n: usize, c: Paint) {
        self.oval(p, [X * r.0, Y * r.1, Z * r.2], n, c);
    }
    pub fn oval(&mut self, p: V, [x, y, z]: [V; 3], n: usize, c: Paint) {
        let steps = (n / 2).max(3);
        self.rings(
            n,
            steps + 1,
            |j, t| {
                let a = (PI - 0.09) * (j as f32 / steps as f32 - 0.5);
                p + y * a.sin() + (x * t.cos() + z * t.sin()) * a.cos()
            },
            c,
            true,
        );
    }
    pub fn line(&mut self, a: V, b: V, r: f32, c: Paint) {
        self.stroke(&[a, b], r, 7, c);
    }
    pub fn stroke(&mut self, path: &[V], r: f32, n: usize, c: Paint) {
        self.spine(&path.iter().map(|p| (*p, r)).collect::<Vec<_>>(), n, c);
    }
    pub fn spine(&mut self, path: &[(V, f32)], n: usize, c: Paint) {
        let mut tangent = (path[1].0 - path[0].0).unit();
        let mut u = if tangent.0.abs() < 0.8 { X } else { Z };
        let mut frames = Vec::new();
        for i in 0..path.len() {
            let h = path[(i + 1).min(path.len() - 1)].0 - path[i.saturating_sub(1)].0;
            if h.length() > 0.0001 {
                tangent = h.unit();
            }
            let v = u.cross(tangent).unit();
            u = tangent.cross(v);
            frames.push((u, v));
        }
        self.rings(
            n,
            path.len(),
            |i, t| {
                let (p, r) = path[i];
                let (u, v) = frames[i];
                p + (u * t.cos() + v * t.sin()) * r
            },
            c,
            true,
        );
    }
    pub fn jewel(&mut self, p: V, x: V, y: V, normal: V, c: Paint) {
        let start = self.mark();
        for d in [x, y, -x, -y, normal, -normal * 0.48] {
            self.push(p + d);
        }
        for i in 0..4 {
            let j = start + (i + 1) % 4;
            self.face(&[start + i, j, start + 4], c, false);
            self.face(&[start + i, start + 5, j], c, false);
        }
    }
    pub fn ring(&mut self, p: V, x: V, y: V, r: f32, n: usize, c: Paint) {
        self.stroke(
            &(0..=n)
                .map(|i| {
                    let a = TAU * i as f32 / n as f32;
                    p + x * a.cos() + y * a.sin()
                })
                .collect::<Vec<_>>(),
            r,
            5,
            c,
        );
    }
}

pub fn curve(a: V, b: V, c: V, t: f32) -> V {
    a.blend(b, t).blend(b.blend(c, t), t)
}
pub fn samples(n: usize, f: impl Fn(f32) -> V) -> Vec<V> {
    (0..=n).map(|i| f(i as f32 / n as f32)).collect()
}

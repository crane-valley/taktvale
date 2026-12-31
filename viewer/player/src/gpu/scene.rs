use super::{
    Vertices,
    api::{Buffer, Raster},
    kit::view::Rows,
    layout,
};
use crate::{
    math::V,
    mesh::{Lamp, Mesh},
};
use std::{ops::Range, sync::Arc};

const NEAR: f32 = 26.;

#[derive(Default)]
pub struct Land {
    pub mesh: Mesh,
    pub patches: Vec<Patch>,
    pub models: Vec<Model>,
    pub rigs: Vec<&'static [u8]>,
}

pub struct Patch {
    pub centre: V,
    pub radius: f32,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Model {
    pub near: Mesh,
    pub far: Mesh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plant {
    pub at: V,
    pub width: f32,
    pub height: f32,
    pub yaw: f32,
    pub tint: u32,
}

impl Plant {
    pub const HERE: Self = Self {
        at: V(0., 0., 0.),
        width: 1.,
        height: 1.,
        yaw: 0.,
        tint: 0xffffff,
    };

    pub(super) fn write(&self, to: &mut Vec<u8>) {
        let V(x, y, z) = self.at;
        let (sin, cos) = self.yaw.sin_cos();
        for v in [x, y, z, self.width, cos, sin, self.height, 0.] {
            to.extend(v.to_le_bytes())
        }
        let [_, r, g, b] = self.tint.to_be_bytes();
        to.extend([r, g, b, 255])
    }
}

#[derive(Default)]
pub struct Page {
    pub centre: V,
    pub radius: f32,
    pub data: Vec<u8>,
    pub plants: Vec<Vec<Plant>>,
    pub lamps: Vec<Lamp>,
}

impl Page {
    pub(super) fn planted(&self) -> (Vec<u8>, Vec<Range<u32>>) {
        let count = self.plants.iter().map(Vec::len).sum::<usize>();
        let mut bytes = Vec::with_capacity(count * layout::PLACE as usize);
        let mut last = 0;
        let spans = self.plants.iter().map(|plants| {
            plants.iter().for_each(|plant| plant.write(&mut bytes));
            let first = last;
            last += plants.len() as u32;
            first..last
        });
        let spans = spans.collect();
        (bytes, spans)
    }
}

pub struct Ground {
    pub centre: V,
    pub radius: f32,
    pub mesh: Vertices,
}

pub struct Held {
    pub page: Arc<Page>,
    pub ground: Option<Vertices>,
    pub plants: Option<(Buffer, Vec<Range<u32>>)>,
}

#[derive(Default)]
pub struct Shapes {
    pub buffer: Option<Buffer>,
    pub spans: Vec<[Range<u32>; 2]>,
}

fn outside(clip: &Rows, at: V, radius: f32) -> bool {
    let [x, y, z, w] = clip;
    let planes = [(x, 1.), (x, -1.), (y, 1.), (y, -1.), (z, -1.)];
    let sided = planes.map(|(row, sign)| std::array::from_fn(|i| w[i] + sign * row[i]));
    sided.iter().chain([z]).any(|p: &[f32; 4]| {
        let ahead = V(p[0], p[1], p[2]);
        ahead.dot(at) + p[3] < -radius * ahead.length()
    })
}

pub struct Still<'a> {
    pub here: Buffer,
    pub land: &'a [Ground],
    pub shapes: &'a Shapes,
    pub pages: Vec<(&'a Held, usize)>,
}

impl<'a> Still<'a> {
    pub fn new(
        here: Buffer,
        land: &'a [Ground],
        shapes: &'a Shapes,
        held: &'a [Held],
        focus: V,
    ) -> Self {
        let far = |page: &Page| (page.centre - focus).length() - page.radius > NEAR;
        Self {
            here,
            land,
            shapes,
            pages: held.iter().map(|h| (h, far(&h.page).into())).collect(),
        }
    }

    pub fn fill(&self, raster: &mut impl Raster, clip: &Rows, near: bool) {
        raster.vertices(1, self.here, 0);
        for ground in self.land {
            if !outside(clip, ground.centre, ground.radius) {
                super::fill(raster, &[ground.mesh])
            }
        }
        let seen = |(held, _): &&(&Held, usize)| !outside(clip, held.page.centre, held.page.radius);
        for (held, _) in self.pages.iter().filter(seen) {
            super::fill(raster, held.ground.as_slice())
        }
        let Some(shapes) = self.shapes.buffer else {
            return;
        };
        raster.vertices(0, shapes, 0);
        for (held, detail) in self.pages.iter().filter(seen) {
            let Some((places, spans)) = &held.plants else {
                continue;
            };
            raster.vertices(1, *places, 0);
            for (shape, span) in self.shapes.spans.iter().zip(spans) {
                let shape = shape[if near { 0 } else { *detail }].clone();
                if !shape.is_empty() && !span.is_empty() {
                    raster.draw(shape, span.clone())
                }
            }
        }
        raster.vertices(1, self.here, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gpu::{api::*, light},
        look::Look,
        math::{Camera, View, X, Y, Z},
    };

    #[test]
    fn pages_are_left_out_only_when_no_part_of_them_can_be_seen() {
        let mut camera = Camera::new(View::Orbit);
        camera.azimuth = 0.;
        let lens = camera.lens(V::default(), V::default(), 16. / 9.);
        let clip = light::eye(&lens);
        let hidden = |at, radius| outside(&clip, at, radius);
        assert!(!hidden(V::default(), 1.));
        assert!(hidden(lens.eye - lens.forward * 9., 5.));
        assert!(!hidden(lens.eye - lens.forward * 9., 10.));
        for side in [lens.right, -lens.right] {
            assert!(hidden(lens.eye + lens.forward * 10. + side * 40., 20.));
            assert!(!hidden(lens.eye + lens.forward * 10. + side * 40., 30.));
        }
        let sun = light::sun(Look::default(), X * 100.);
        assert!(!outside(&sun, X * 100. + Z * 10., 1.));
        assert!(outside(&sun, Y * 3., 10.));
    }

    #[derive(Default)]
    struct Drawn(Vec<Range<u32>>);

    impl Raster for Drawn {
        type Commands = ();

        fn pipeline(&mut self, _: Pipeline) {}
        fn group(&mut self, _: usize, _: Group) {}
        fn data(&mut self, _: &[u8]) {}
        fn vertices(&mut self, _: usize, _: Buffer, _: u64) {}
        fn indices(&mut self, _: Buffer, _: u64, _: IndexFormat) {}
        fn viewport(&mut self, _: Rect) {}
        fn scissor(&mut self, _: Rect) {}
        fn draw(&mut self, vertices: Range<u32>, _: Range<u32>) {
            self.0.push(vertices)
        }
        fn draw_indexed(&mut self, _: Range<u32>, _: i32, _: Range<u32>) {}
        fn draw_indirect(&mut self, _: Buffer, _: u64, _: u32) {}
        fn draw_indexed_indirect(&mut self, _: Buffer, _: u64, _: u32) {}
        fn end(self) {}
    }

    #[test]
    fn a_lamp_draws_only_the_patches_in_its_reach_and_the_mesh_around_them() {
        let mut buffers = Pool::<BufferKind, ()>::new(DeviceId::next());
        let mut ground = |centre, radius, count| Ground {
            centre,
            radius,
            mesh: (buffers.insert(()), count),
        };
        let land = [
            ground(V::default(), 1., 3),
            ground(X * 40., 1., 6),
            ground(V::default(), f32::INFINITY, 9),
        ];
        let here = buffers.insert(());
        let shapes = Shapes::default();
        let still = Still::new(here, &land, &shapes, &[], V::default());
        let lamp = Lamp {
            at: Y,
            radius: 3.,
            tint: V::default(),
            intensity: 1.,
            spread: 0.,
        };
        let mut drawn = Drawn::default();
        for face in 0..6 {
            still.fill(&mut drawn, &light::face(&lamp, face), true)
        }
        let times = |count: u32| drawn.0.iter().filter(|v| v.end == count).count();
        assert!(times(3) > 0);
        assert_eq!([times(6), times(9)], [0, 6]);
    }

    #[test]
    fn plants_of_one_kind_lie_together_in_the_order_of_the_kinds() {
        let page = Page {
            plants: vec![vec![Plant::HERE; 3], vec![], vec![Plant::HERE; 2]],
            ..Page::default()
        };
        let (bytes, spans) = page.planted();
        assert_eq!(spans, [0..3, 3..3, 3..5]);
        assert_eq!(bytes.len(), 5 * layout::PLACE as usize);
    }
}

//! Conservative reflection receivers from the same grid drawn into main depth.
use crate::{
    creek::ground::Geometry,
    forest_pack::STRIDE,
    math::{Lens, V},
};

#[derive(Clone, Copy)]
struct Patch {
    x: [f32; 2],
    z: [f32; 2],
    high: f32,
    low: f32,
}

pub(super) struct Receivers {
    rim: f32,
    radius: f32,
    land: Vec<Patch>,
    water: Vec<Patch>,
}

impl Receivers {
    pub(super) fn new(terrain: &Geometry) -> Self {
        let vertices = terrain.bytes.as_chunks::<STRIDE>().0;
        let side = vertices.len().isqrt();
        assert_eq!(side * side, vertices.len());
        let point = |x: usize, z: usize| {
            let v = &vertices[z * side + x];
            let f = |i: usize| f32::from_le_bytes(v[i..i + 4].try_into().unwrap());
            V(f(0), f(4), f(8))
        };
        let last = side - 1;
        let mut land = Vec::new();
        let mut water = Vec::new();
        let mut rim = f32::INFINITY;
        for z in (0..last).step_by(6) {
            let end_z = (z + 6).min(last);
            for x in (0..last).step_by(6) {
                let end_x = (x + 6).min(last);
                let lo = point(x, z);
                let hi = point(end_x, end_z);
                let mut tile = Patch {
                    x: [lo.0, hi.0],
                    z: [lo.2, hi.2],
                    high: f32::NEG_INFINITY,
                    low: f32::INFINITY,
                };
                for j in z..=end_z {
                    for i in x..=end_x {
                        let h = point(i, j).1;
                        tile.high = tile.high.max(h);
                        tile.low = tile.low.min(h);
                        if i == 0 || j == 0 || i == last || j == last {
                            rim = rim.min(h);
                        }
                    }
                }
                land.push(tile);
                if tile.low <= 0.24 {
                    water.push(tile);
                }
            }
        }
        let lo = point(0, 0);
        let hi = point(last, last);
        let radius = (-lo.0).min(-lo.2).min(hi.0).min(hi.2);
        Self {
            rim,
            radius,
            land,
            water,
        }
    }

    pub(super) fn visible(&self, lens: Lens, height: u32) -> bool {
        let Lens {
            eye,
            forward,
            up,
            right,
            focal,
            aspect,
        } = lens;
        // develop() only samples the plane y=0 in front of the eye, before
        // view depth 65. Reject views where even the steepest ray misses.
        if eye.1 <= 0.
            || forward.1 - (up.1.abs() + right.1.abs() * aspect) / focal > -eye.1 / 65. + 0.001
        {
            return false;
        }
        // Keep the full pass for very wide or small windows, high cameras
        // that could see beyond the grid, and near planes touching terrain.
        if height < 720 || focal < 0.75 || aspect > 3. || Lens::NEAR > 0.06 || Lens::FAR < 66. {
            return true;
        }
        // The outer edge ends the solid ground. If a downward ray could
        // cross it above the lowest edge vertex, retain the mirror. A ray
        // reaching y=0 by depth 65 has dropped at least eye.y * t/65 at t.
        let to_edge = self.radius - eye.0.abs().max(eye.2.abs());
        let speed = (1. + (1. + aspect * aspect) / (focal * focal)).sqrt() + 0.001;
        let t = to_edge / speed;
        if to_edge <= 0.4 || (t <= 65.1 && eye.1 * (1. - t / 65.) + 0.24 >= self.rim) {
            return true;
        }
        // At these lens bounds the entire near plane is within 0.27 m.
        if self
            .land
            .iter()
            .any(|p| p.high + 0.4 >= eye.1 && p.near(eye))
        {
            return true;
        }
        // A continuous terrain crossing before the water plane occludes
        // it. At depth 65 the gap between the pixel centre and the MSAA
        // depth sample is at most sqrt(2)*65/(720*0.75) metres. Include
        // all tiles reaching 0.24 m and expand their xz footprint too.
        let h = forward * (aspect / focal);
        let v = forward * (1. / focal);
        let planes = [h + right, h - right, v + up, v - up, forward];
        let margin = 0.04 + 1.5 * 65. / (height as f32 * focal);
        self.water
            .iter()
            .any(|p| p.low <= margin && p.intersects(eye, &planes, margin))
    }
}

impl Patch {
    fn near(self, eye: V) -> bool {
        eye.0 >= self.x[0] - 0.4
            && eye.0 <= self.x[1] + 0.4
            && eye.2 >= self.z[0] - 0.4
            && eye.2 <= self.z[1] + 0.4
    }
    fn intersects(self, eye: V, planes: &[V; 5], margin: f32) -> bool {
        planes.iter().all(|&n| {
            let x = if n.0 >= 0. {
                self.x[1] + margin
            } else {
                self.x[0] - margin
            };
            let z = if n.2 >= 0. {
                self.z[1] + margin
            } else {
                self.z[0] - margin
            };
            (V(x, 0., z) - eye).dot(n) >= -0.01
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creek::{
        ground::Ground,
        scene::{Scene, Shot},
    };
    use crate::math::{X, Y, Z};

    #[test]
    fn retain_water_and_uncertain_views_and_reject_dry_ones() {
        let scene = Scene::read(None).unwrap();
        let lens = |name: &str| scene.cameras[name].lens(16. / 9.).unwrap();
        for lean in [false, true] {
            let bounds = Receivers::new(&Geometry::terrain(Ground::new(&scene), lean));
            for name in ["canopy", "camp", "lantern", "embers", "hatchet"] {
                assert!(!bounds.visible(lens(name), 1080), "{name} {lean}");
            }
            for name in ["brook", "cove", "crossing", "sprig", "trail"] {
                assert!(bounds.visible(lens(name), 1080), "{name} {lean}");
            }
            let dry = lens("camp");
            assert!(bounds.visible(dry, 719));
            assert!(bounds.visible(Lens { aspect: 3.1, ..dry }, 1080));
            assert!(bounds.visible(
                Lens {
                    eye: V(3., 0.24, 0.),
                    ..dry
                },
                1080
            ));
            assert!(bounds.visible(
                Lens {
                    eye: V(22., 12., 22.),
                    focal: 0.75,
                    ..dry
                },
                1080
            ));
        }
    }

    #[test]
    fn rays_to_submerged_vertices_keep_the_reflection() {
        let mut scene = Scene::read(None).unwrap();
        for (seed, width, lean) in [(7, 0.65, false), (304, 2.6, true)] {
            scene.creek.width = width;
            scene.seed = seed;
            let terrain = Geometry::terrain(Ground::new(&scene), lean);
            let bounds = Receivers::new(&terrain);
            let points = terrain.bytes.as_chunks::<STRIDE>().0;
            let mut seen = 0;
            for vertex in points.iter().step_by(13) {
                let f = |i: usize| f32::from_le_bytes(vertex[i..i + 4].try_into().unwrap());
                if f(4) > 0. {
                    continue;
                }
                let aim = V(f(0), 0., f(8));
                let eye = aim + X * 4. + Y * 2. + Z;
                let shot = Shot {
                    eye: eye.array(),
                    aim: aim.array(),
                    focal: 4.,
                    aperture_mm: 0.,
                };
                let lens = shot.lens(1.).unwrap();
                assert!(bounds.visible(lens, 1080));
                seen += 1;
            }
            assert!(seen > 50);
        }
    }
}

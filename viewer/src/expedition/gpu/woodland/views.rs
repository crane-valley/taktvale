use super::*;
use crate::{
    creek::{scene::vec3, site::Instance},
    math::Y,
};
pub struct Cascades {
    pub near: bool,
    pub far: bool,
}

fn cascades(centre: [f32; 2], extent: [f32; 2], regions: [[f32; 4]; 2]) -> Cascades {
    let delta = |i: usize| {
        let [x, y, w, _] = regions[i];
        let dx = (centre[0] - x).abs();
        let dy = (centre[1] - y).abs();
        (
            (dx - extent[0]).max(dy - extent[1]) - w,
            (dx + extent[0]).max(dy + extent[1]),
        )
    };
    let (gap, outer) = delta(0);
    let far_pitch = regions[1][3];
    // Include the entire blend band, receiver offset and bilinear shadow footprint.
    let inside = outer + 4. * far_pitch < 0.82 * regions[0][2];
    Cascades {
        near: gap <= 0.,
        far: !inside && delta(1).0 <= 0.,
    }
}

// A stable trunk-to-crown footprint selects detail, never visibility. Trees
// outside it still use the distant silhouette. Use the trunk's ground height
// to avoid moving this boundary when the observer crosses uneven terrain.
pub fn reaches_walk(root: V, crown: V, sun: V) -> bool {
    let tip = crown - sun * ((crown.1 - root.1) / sun.1);
    let mut enter = 0f32;
    let mut leave = 1f32;
    for (origin, delta) in [(root.0, tip.0 - root.0), (root.2, tip.2 - root.2)] {
        let bound = crate::creek::scene::WALK_RADIUS;
        if delta.abs() < 1e-6 {
            if origin.abs() > bound {
                return false;
            }
        } else {
            let a = (-bound - origin) / delta;
            let b = (bound - origin) / delta;
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
    }
    enter <= leave
}
fn shadow_regions(eye: [f32; 2], resolution: u32) -> [[f32; 4]; 2] {
    [11.5, 43.].map(|r| {
        let pitch = 2. * r / resolution as f32;
        let snap = |f: f32| (f / pitch).round() * pitch;
        [snap(eye[0]), snap(eye[1]), r, pitch]
    })
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub look: lighting::Look,
    pub levels: u8,
    pub post: lighting::Post,
    pub bounce: lighting::Bounce,
    pub passes: u8,
    pub reflections: lighting::Reflections,
    pub wind_history: bool,
}

impl Settings {
    fn filter_subpixel_detail(self) -> bool {
        // A second filter softens the new edges already reconstructed by wind history.
        !self.wind_history && !self.look.lean && self.post == lighting::Post::On
    }
}

#[cfg(not(fir_creek_standalone))]
impl From<&Gpu> for Settings {
    fn from(gpu: &Gpu) -> Self {
        Self {
            look: gpu.look,
            levels: gpu.levels,
            post: gpu.post,
            bounce: gpu.bounce,
            passes: gpu.passes,
            reflections: gpu.reflections,
            wind_history: false,
        }
    }
}

impl From<&Settings> for Settings {
    fn from(settings: &Settings) -> Self {
        *settings
    }
}

pub struct Views {
    pub main: Lens,
    pub mirror: Lens,
    pub sun: V,
    x: V,
    y: V,
    regions: [[f32; 4]; 2],
    rotation: f32,
}
impl Views {
    pub fn new(
        settings: impl Into<Settings>,
        site: &Site,
        frame: &Frame<'_>,
        resolution: u32,
    ) -> Self {
        let settings = settings.into();
        let main = frame.lens;
        let flip = |p: V| V(p.0, -p.1, p.2);
        let mirror = Lens {
            eye: flip(main.eye),
            up: flip(main.up),
            right: flip(main.right),
            forward: flip(main.forward),
            ..main
        };
        let sky = &site.scene.sky;
        let [yaw, elevation] = sky.sun_degrees.map(f32::to_radians);
        let altitude = match settings.look.light {
            1 => elevation.min(0.236),
            2 => 0.91,
            _ => elevation,
        };
        let (s, c) = altitude.sin_cos();
        let sun = V(c * yaw.sin(), s, -c * yaw.cos()).unit();
        let original = vec3(site.pack.index.skies[&sky.probe].sun);
        let rotation = original.0.atan2(-original.2) - yaw;
        let x = sun.cross(Y).unit();
        let y = x.cross(sun);
        let regions = shadow_regions([main.eye.dot(x), main.eye.dot(y)], resolution);
        Self {
            main,
            mirror,
            sun,
            x,
            y,
            regions,
            rotation,
        }
    }
    pub fn texel(&self, layer: usize) -> f32 {
        self.regions[layer][3]
    }
    pub fn casters(&self, c: V, pose: Instance, ext: V, r: f32) -> Cascades {
        let delta = [self.x.dot(c), self.y.dot(c)];
        let [a, b, d] = pose.basis;
        let span = |n: V| a.dot(n).abs() * ext.0 + b.dot(n).abs() * ext.1 + d.dot(n).abs() * ext.2;
        let local = c - pose.pos;
        let height = (local.1 + span(Y)).max(0.);
        // wind_flex is bounded by sqrt(1 + 0.24^2) + 0.29, including vertical drag.
        let sway = match pose.kind {
            2..=4 => {
                let sideways = local.0.hypot(local.2) + r;
                1.33 * (height * 0.025
                    + 0.092
                    + sideways * if pose.kind == 2 { 0.021 } else { 0.095 })
            }
            5..=8 => 1.33 * height * if pose.kind == 6 { 0.38 } else { 0.19 },
            _ => 0.,
        };
        let sx = span(self.x) + sway + 0.01;
        let sy = span(self.y) + sway + 0.01;
        cascades(delta, [sx, sy], self.regions)
    }
    pub fn bytes(
        &self,
        settings: impl Into<Settings>,
        site: &Site,
        frame: &Frame<'_>,
        pass: usize,
        reflect: bool,
        omit: Option<Omit>,
    ) -> Vec<u8> {
        let settings = settings.into();
        let scene = &site.scene;
        let sky = &scene.sky;
        let mut out = Vec::new();
        let mut add = |v: V, a: f32| {
            for k in [v.0, v.1, v.2, a] {
                out.extend(k.to_ne_bytes());
            }
        };
        let lens = if pass == stream::MIRROR {
            self.mirror
        } else {
            self.main
        };
        let time = settings.look.light as usize;
        add(lens.eye, f32::from(settings.filter_subpixel_detail()));
        add(lens.right, f32::from(settings.look.lean));
        add(lens.up, 1.);
        add(lens.forward, f32::from(pass == stream::MIRROR));
        add(frame.focus, settings.levels as f32);
        add(self.sun, sky.sun_power * [1., 0.76, 0.17][time]);
        add(V(lens.focal, lens.aspect, Lens::NEAR), Lens::FAR);
        add(
            V(
                frame.seconds,
                pass.saturating_sub(1) as f32,
                settings.post as u8 as f32,
            ),
            settings.bounce as u8 as f32,
        );
        add(
            V(
                sky.sky_power * [1., 0.61, 0.21][time],
                sky.haze,
                sky.exposure * [1., 1.18, 1.46][time],
            ),
            sky.leaf_transmission,
        );
        let flicker =
            1. + 0.09 * (frame.seconds * 13.).sin() + 0.049 * (frame.seconds * 22.62).cos();
        add(site.fire + Y * 0.27, scene.camp.flame * flicker);
        add(site.light, scene.camp.lantern);
        let water = scene.creek;
        add(
            V(water.ripple, water.flow, water.absorption),
            f32::from(reflect),
        );
        let (s, c) = self.rotation.sin_cos();
        add(V(s, c, time as f32), scene.forest.moss);
        add(self.x, settings.passes as f32);
        add(self.y, settings.reflections as u8 as f32);
        for [x, y, z, t] in self.regions {
            add(V(x, y, z), t);
        }
        for rgb in site.pack.index.skies[&sky.probe].diffuse {
            add(vec3(rgb), 0.);
        }
        let [focus, aperture] = frame.moving.creek_focus;
        add(
            V(
                focus,
                if optical(settings, frame) {
                    aperture * 0.001
                } else {
                    0.
                },
                f32::from(omit == Some(Omit::SurfaceShadows)),
            ),
            f32::from(omit == Some(Omit::Shafts)),
        );
        out
    }
}

pub fn optical(settings: impl Into<Settings>, frame: &Frame<'_>) -> bool {
    let settings = settings.into();
    frame.moving.creek_focus[1] > 0.
        && settings.post == lighting::Post::On
        && settings.bounce != lighting::Bounce::Only
        && settings.reflections != lighting::Reflections::Only
}

#[cfg(not(fir_creek_standalone))]
pub struct View {
    pub uniforms: Buffer,
    pub group: BindGroup,
}
#[cfg(not(fir_creek_standalone))]
pub struct Atlas {
    pub size: u32,
    pub views: [TextureView; 2],
    pub layers: TextureView,
    pub compare: Sampler,
    pub camp: [TextureView; 12],
    local: TextureView,
    pub cached: bool,
}
#[cfg(not(fir_creek_standalone))]
impl Atlas {
    pub fn new(dev: &Device, size: u32) -> Self {
        let map = attachment(
            dev,
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 2,
            },
            DEPTH,
            1,
            TextureUsages::TEXTURE_BINDING,
        );
        let views = [0, 1].map(|i| {
            map.create_view(&TextureViewDescriptor {
                base_array_layer: i,
                array_layer_count: Some(1),
                dimension: Some(TextureViewDimension::D2),
                ..Default::default()
            })
        });
        let layers = map.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let compare = dev.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let n = size / 4;
        let bulbs = attachment(
            dev,
            Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: 12,
            },
            DEPTH,
            1,
            TextureUsages::TEXTURE_BINDING,
        );
        let camp = std::array::from_fn(|face| {
            bulbs.create_view(&TextureViewDescriptor {
                base_array_layer: face as u32,
                array_layer_count: Some(1),
                dimension: Some(TextureViewDimension::D2),
                ..Default::default()
            })
        });
        let local = bulbs.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self {
            size,
            views,
            layers,
            compare,
            camp,
            local,
            cached: false,
        }
    }
}
#[cfg(not(fir_creek_standalone))]
pub fn bind(
    gpu: &Gpu,
    program: &Programs,
    atlas: &Atlas,
    maps: &Surfaces,
    site: &Site,
) -> [View; 16] {
    let dev = &gpu.device;
    let coverage = maps::ambient(gpu, site);
    let linear = |address_mode_u, address_mode_v, anisotropy_clamp| {
        dev.create_sampler(&SamplerDescriptor {
            address_mode_u,
            address_mode_v,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            anisotropy_clamp,
            ..Default::default()
        })
    };
    let tile = linear(
        AddressMode::Repeat,
        AddressMode::Repeat,
        if gpu.look.lean { 2 } else { 8 },
    );
    let clamp = linear(AddressMode::ClampToEdge, AddressMode::ClampToEdge, 1);
    let silhouette = linear(AddressMode::Repeat, AddressMode::Repeat, 2);
    std::array::from_fn(|i| {
        let uniforms = dev.create_buffer(&BufferDescriptor {
            label: Some("Woodland camera"),
            size: lighting::BYTES,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut entries = vec![
            buffer(0, &uniforms),
            sampler(2, if i == stream::FAR { &silhouette } else { &tile }),
            gpu.air.map(),
            gpu.air.filter(),
        ];
        let layout = if i >= stream::NEAR {
            &program.depth
        } else {
            entries.extend([
                tex(1, &maps.sky),
                tex(3, &atlas.layers),
                sampler(4, &atlas.compare),
                tex(5, &coverage),
                sampler(6, &clamp),
                tex(7, &atlas.local),
            ]);
            &program.lens
        };
        let group = group(dev, layout, &entries);
        View { uniforms, group }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subpixel_filter_is_for_the_spatial_full_view() {
        let look = lighting::Look::default();
        let mut settings = Settings {
            look,
            levels: look.levels(),
            post: lighting::Post::On,
            bounce: look.bounce(),
            passes: look.passes(),
            reflections: look.specular(),
            wind_history: false,
        };
        assert!(settings.filter_subpixel_detail());
        settings.wind_history = true;
        assert!(!settings.filter_subpixel_detail());
        settings.wind_history = false;
        settings.look.lean = true;
        assert!(!settings.filter_subpixel_detail());
        settings.look.lean = false;
        for post in [
            lighting::Post::Off,
            lighting::Post::Bloom,
            lighting::Post::Occlusion,
            lighting::Post::Shafts,
        ] {
            settings.post = post;
            assert!(!settings.filter_subpixel_detail());
        }
    }

    #[test]
    fn shadow_regions_snap_and_overlap_even_at_the_low_resolution() {
        for resolution in [1024, 2048] {
            let at = shadow_regions([0.; 2], resolution);
            let pitch = at[0][3];
            assert_eq!(
                at,
                shadow_regions([0.49 * pitch, -0.49 * pitch], resolution)
            );
            assert_eq!(shadow_regions([0.51 * pitch, 0.], resolution)[0][0], pitch);
            let select = |x, e| cascades([x, 0.], [e, 0.1], at);
            let core = select(0., 0.5);
            assert!(core.near && !core.far);
            let filter = select(at[0][2] * 0.82 - 3. * at[1][3], 0.);
            assert!(filter.near && filter.far);
            let edge = select(12., 0.5);
            assert!(edge.near && edge.far);
            let outside = select(12., 0.49);
            assert!(!outside.near && outside.far);
            assert!(select(46., 3.).far);
            assert!(!select(46., 2.9).far);
            let canopy = cascades([0., -15.], [0.25, 7.], at);
            assert!(canopy.near && canopy.far);
        }
    }

    #[test]
    fn branch_detail_follows_sunlight_across_the_walk() {
        let casts = |root: V, light: V| reaches_walk(root, root + Y * 12., light.unit());
        let east = V(1., 1., 0.);
        let far = V(26., 2., 0.);
        assert!(casts(far, east));
        assert!(!casts(far, Y));
        assert!(!casts(far, V(-1., 1., 0.)));
        assert!(casts(V(16., 0., -16.), Y));
        assert!(!casts(V(26., 0., -16.1), east));
        assert!(casts(V(26., 0., -24.), V(1., 1., -1.)));
        assert!(!casts(V(26., 0., -15.), V(1., 1., 1.)));
    }

    #[test]
    fn bilinear_pairs_match_a_normalized_tent_at_subtexel_offsets() {
        for step in 0..=256 {
            let f = step as f32 / 256.;
            let left = 3. - 2. * f;
            let right = 1. + 2. * f;
            let lo = (2. - f) / left;
            let hi = f / right;
            let weights = [(1. - lo) * left, lo * left, (1. - hi) * right, hi * right];
            for (got, want) in weights.into_iter().zip([1. - f, 2. - f, 1. + f, f]) {
                assert!((got - want).abs() < 1e-6);
            }
            assert!((weights.iter().sum::<f32>() / 4. - 1.).abs() < 1e-6);
        }
    }
}

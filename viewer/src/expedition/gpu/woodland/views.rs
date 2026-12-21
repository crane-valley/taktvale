use super::*;
use crate::{creek::scene::vec3, math::Y};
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
    pub fn new(gpu: &Gpu, site: &Site, frame: &Frame<'_>, resolution: u32) -> Self {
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
        let altitude = match gpu.look.light {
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
        let regions = [11.5, 43.].map(|r| {
            let pitch = 2. * r / resolution as f32;
            let snap = |f: f32| (f / pitch).round() * pitch;
            [snap(main.eye.dot(x)), snap(main.eye.dot(y)), r, pitch]
        });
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
    pub fn interior(&self, c: V, r: f32) -> bool {
        let [x, y, side, _] = self.regions[0];
        let edge = side * 0.8;
        (self.x.dot(c) - x).abs() + r < edge && (self.y.dot(c) - y).abs() + r < edge
    }
    pub fn casts(&self, centre: V, r: f32, i: usize) -> bool {
        let [x, y, w, _] = self.regions[i];
        (self.x.dot(centre) - x).abs() < w + r && (self.y.dot(centre) - y).abs() < w + r
    }
    pub fn bytes(
        &self,
        gpu: &Gpu,
        site: &Site,
        frame: &Frame<'_>,
        pass: usize,
        reflect: bool,
        omit: Option<Omit>,
    ) -> Vec<u8> {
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
        let time = gpu.look.light as usize;
        add(lens.eye, 0.);
        add(lens.right, f32::from(gpu.look.lean));
        add(lens.up, 1.);
        add(lens.forward, f32::from(pass == stream::MIRROR));
        add(frame.focus, gpu.levels as f32);
        add(self.sun, sky.sun_power * [1., 0.76, 0.17][time]);
        add(V(lens.focal, lens.aspect, Lens::NEAR), Lens::FAR);
        add(
            V(
                frame.seconds,
                pass.saturating_sub(1) as f32,
                gpu.post as u8 as f32,
            ),
            gpu.bounce as u8 as f32,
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
        add(self.x, gpu.passes as f32);
        add(self.y, gpu.reflections as u8 as f32);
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
                if optical(gpu, frame) {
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

pub fn optical(gpu: &Gpu, frame: &Frame<'_>) -> bool {
    frame.moving.creek_focus[1] > 0.
        && gpu.post == lighting::Post::On
        && gpu.bounce != lighting::Bounce::Only
        && gpu.reflections != lighting::Reflections::Only
}

pub struct View {
    pub uniforms: Buffer,
    pub group: BindGroup,
}
pub struct Atlas {
    pub size: u32,
    pub views: [TextureView; 2],
    pub layers: TextureView,
    pub compare: Sampler,
    pub camp: [TextureView; 12],
    local: TextureView,
    pub cached: bool,
}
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
    std::array::from_fn(|i| {
        let uniforms = dev.create_buffer(&BufferDescriptor {
            label: Some("Woodland camera"),
            size: lighting::BYTES,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut entries = vec![
            buffer(0, &uniforms),
            sampler(2, &tile),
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

use super::*;
use crate::forest_pack::Pack;

fn texture(device: &Device, size: Extent3d, format: TextureFormat, levels: u32) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some("Forest material"),
        size,
        mip_level_count: levels,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn surface(
    gpu: &Gpu,
    pack: &Pack,
    layers: &BindGroupLayout,
    keys: &[&str],
) -> Result<(BindGroup, u64)> {
    let index = &pack.index.materials;
    let source = index.get(keys[0]).context("Missing base layer")?;
    let skip = u32::from(gpu.look.lean && source.size >= 1024);
    let side = source.size >> skip;
    let extent = Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: keys.len() as u32,
    };
    let dev = &gpu.device;
    let maps = [
        TextureFormat::Bc3RgbaUnormSrgb,
        TextureFormat::Bc5RgUnorm,
        TextureFormat::Bc3RgbaUnorm,
    ]
    .map(|fmt| texture(dev, extent, fmt, source.levels() - skip));
    let mut bytes = 0;
    for (layer, name) in keys.iter().enumerate() {
        let m = index
            .get(*name)
            .with_context(|| format!("Missing soil layer {name}"))?;
        ensure!(m.size == source.size, "Different layer size");
        let data = pack.read(&m.region)?;

        let mut rest = data.as_slice();
        for tex in &maps {
            for level in 0..source.levels() {
                let n = source.size >> level;
                let (pixels, more) = rest.split_at((n * n) as usize);
                rest = more;
                if level < skip {
                    continue;
                }
                bytes += pixels.len() as u64;
                gpu.queue.write_texture(
                    TexelCopyTextureInfo {
                        texture: tex,
                        mip_level: level - skip,
                        origin: Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: TextureAspect::All,
                    },
                    pixels,
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(n * 4),
                        rows_per_image: None,
                    },
                    Extent3d {
                        width: n,
                        height: n,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        ensure!(rest.is_empty(), "Trailing material bytes");
    }
    let [colour, normals, packed] = maps.map(|tex| {
        tex.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        })
    });
    let name = keys[0];
    let flags = [
        source.cutout,
        name.contains("-far-"),
        name == "sprays" || name.ends_with("-twigs"),
        matches!(name, "trunk-a" | "trunk-b" | "pine" | "bark"),
    ];
    let data = flags.map(|f| f32::from(f).to_ne_bytes());
    let info = dev.create_buffer_init(&BufferInitDescriptor {
        label: Some("Foliage flags"),
        contents: data.as_flattened(),
        usage: BufferUsages::UNIFORM,
    });
    let bind = group(
        dev,
        layers,
        &[
            tex(0, &colour),
            tex(1, &normals),
            tex(2, &packed),
            buffer(3, &info),
        ],
    );
    Ok((bind, bytes))
}

pub struct Surfaces {
    pub maps: BTreeMap<String, BindGroup>,
    pub sky: TextureView,
    pub bytes: u64,
}
impl Surfaces {
    pub fn open(gpu: &Gpu, site: &Site, programs: &Programs) -> Result<Self> {
        let pack = &site.pack;
        let mut maps = BTreeMap::new();
        let mut bytes = 0;
        let ground = ["trail", "litter", "river", "lichen"];
        ensure!(
            pack.index
                .materials
                .values()
                .map(|m| m.region.length)
                .sum::<u64>()
                <= 400 << 20,
            "Surface budget exceeded"
        );
        let mut queued = 0;
        for key in pack.index.materials.keys() {
            if ground[1..].contains(&key.as_str()) {
                continue;
            }
            let single = [key.as_str()];
            let names: &[&str] = if key == "trail" { &ground } else { &single };
            let (bind, n) = surface(gpu, pack, &programs.layers, names)?;
            bytes += n;
            queued += n;
            if queued >= 32 << 20 {
                gpu.queue.submit([]);
                queued = 0;
            }
            maps.insert(key.clone(), bind);
        }
        ensure!(
            ["trail", "pine", "linen"]
                .iter()
                .all(|k| maps.contains_key(*k))
                && pack.index.models.values().all(|m| m
                    .levels
                    .iter()
                    .all(|l| l.groups.iter().all(|g| maps.contains_key(&g.material)))),
            "Incompatible forest layers"
        );
        let probe = &pack.index.skies[&site.scene.sky.probe];
        let [w, h] = probe.size;
        let env = texture(
            &gpu.device,
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            TextureFormat::Rgb9e5Ufloat,
            probe.levels(),
        );
        let data = pack.read(&probe.region)?;
        let mut rest = data.as_slice();
        for level in 0..probe.levels() {
            let width = (w >> level).max(1);
            let height = (h >> level).max(1);
            let (pixels, more) = rest.split_at((width * height * 4) as usize);
            gpu.queue.write_texture(
                TexelCopyTextureInfo {
                    mip_level: level,
                    ..env.as_image_copy()
                },
                pixels,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            rest = more;
        }
        let sky = env.create_view(&Default::default());
        Ok(Self {
            maps,
            sky,
            bytes: bytes + probe.region.length,
        })
    }
}

pub fn ambient(gpu: &Gpu, site: &Site) -> TextureView {
    // Store broad sky visibility and near-ground contact separately. World texels are 10 cm.
    const N: i32 = 512;
    let mut field = vec![[255u8; 4]; (N * N) as usize];
    for (name, items) in &site.props {
        let (shade, foot) = match name.split('-').next().unwrap() {
            "fir" => (4.1, 0.96),
            "young" => (2.9, 0.5),
            "sapling" => (0.53, 0.27),
            "boulder" => (1.2, 1.91),
            "stone" => (0.61, 0.98),
            "stump" => (0.7, 0.77),
            "snag" => (1.4, 1.47),
            "fern" => (0.31, 0.27),
            "hearth" => (0.35, 0.94),
            "stool" => (0.5, 0.45),
            "grass" => (0., 0.126),
            _ => continue,
        };
        for obj in items {
            let scale = obj.basis[0].length();
            let x = obj.pos.0 * 10. + 256.;
            let z = obj.pos.2 * 10. + 256.;
            for (i, r, amount) in [
                (0, shade * scale * 10., 0.39),
                (1, foot * scale * 10., 0.78),
            ] {
                if r < 0.8 {
                    continue;
                }
                for j in ((z - r).floor() as i32).max(0)..((z + r).ceil() as i32).min(N) {
                    for k in ((x - r).floor() as i32).max(0)..((x + r).ceil() as i32).min(N) {
                        let d =
                            ((k as f32 + 0.5 - x).powi(2) + (j as f32 + 0.5 - z).powi(2)) / (r * r);
                        if d >= 1. {
                            continue;
                        }
                        let c = &mut field[(j * N + k) as usize][i];
                        *c = ((*c as f32) * (1. - amount * (1. - d).powi(2))) as u8;
                    }
                }
            }
        }
    }
    for j in 0..N {
        for k in 0..N {
            let coord = |i: i32| (i as f32 + 0.5) * 0.1 - 25.6;
            let h = site.ground.height(coord(k), coord(j));
            let quantized = ((h + 2.) * 2048.).clamp(0., 65535.).round() as u16;
            field[(j * N + k) as usize][2..].copy_from_slice(&quantized.to_be_bytes());
        }
    }
    let size = Extent3d {
        width: N as u32,
        height: N as u32,
        depth_or_array_layers: 1,
    };
    let map = texture(&gpu.device, size, TextureFormat::Rgba8Unorm, 1);
    gpu.queue.write_texture(
        map.as_image_copy(),
        field.as_flattened(),
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * N as u32),
            rows_per_image: None,
        },
        size,
    );
    map.create_view(&Default::default())
}

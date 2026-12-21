use super::*;
use crate::forest_pack::{Pack, Surface};

const GROUND: [&str; 4] = ["trail", "litter", "river", "lichen"];
const SURFACE_BUDGET: u64 = 400 << 20;

struct Plan<'a> {
    pack: &'a Pack,
    names: &'a [&'a str],
    source: &'a Surface,
    skip: u32,
}

impl Plan<'_> {
    fn key(&self) -> &str {
        self.names[0]
    }

    fn side(&self) -> u32 {
        self.source.size >> self.skip
    }

    fn mips(&self) -> u32 {
        self.source.levels() - self.skip
    }

    fn layers(&self) -> u32 {
        self.names.len() as u32
    }

    fn flags(&self) -> [u8; 16] {
        let name = self.key();
        [
            self.source.cutout,
            name.contains("-far-"),
            name == "sprays" || name.ends_with("-twigs"),
            matches!(name, "trunk-a" | "trunk-b" | "pine" | "bark"),
        ]
        .map(|flag| f32::from(flag).to_ne_bytes())
        .as_flattened()
        .try_into()
        .expect("Four floats are 16 bytes")
    }

    fn visit_mips(&self, mut visit: impl FnMut(u32, usize, u32, u32, &[u8])) -> Result<()> {
        for (layer, name) in self.names.iter().enumerate() {
            let source = self
                .pack
                .index
                .materials
                .get(*name)
                .with_context(|| format!("Missing soil layer {name}"))?;
            ensure!(source.size == self.source.size, "Different layer size");
            let data = self.pack.read(&source.region)?;
            layer_mips(source, self.skip, &data, |plane, level, side, pixels| {
                visit(layer as u32, plane, level, side, pixels);
            })?;
        }
        Ok(())
    }
}

fn layer_mips(
    source: &Surface,
    skip: u32,
    mut data: &[u8],
    mut visit: impl FnMut(usize, u32, u32, &[u8]),
) -> Result<()> {
    for plane in 0..3 {
        for level in 0..source.levels() {
            let side = source.size >> level;
            let (pixels, rest) = data
                .split_at_checked((side * side) as usize)
                .context("Short material mip")?;
            data = rest;
            if level >= skip {
                visit(plane, level - skip, side, pixels);
            }
        }
    }
    ensure!(data.is_empty(), "Trailing material bytes");
    Ok(())
}

fn plans(pack: &Pack, lean: bool, mut visit: impl FnMut(Plan<'_>) -> Result<()>) -> Result<()> {
    let materials = &pack.index.materials;
    ensure!(
        materials.values().map(|m| m.region.length).sum::<u64>() <= SURFACE_BUDGET,
        "Surface budget exceeded"
    );
    for (key, source) in materials {
        if GROUND[1..].contains(&key.as_str()) {
            continue;
        }
        let single = [key.as_str()];
        let names: &[&str] = if key == "trail" { &GROUND } else { &single };
        visit(Plan {
            pack,
            names,
            source,
            skip: u32::from(lean && source.size >= 1024),
        })?;
    }
    let bindable = |key| !GROUND[1..].contains(&key) && materials.contains_key(key);
    ensure!(
        ["trail", "pine", "linen"].into_iter().all(bindable)
            && pack.index.models.values().all(|model| model
                .levels
                .iter()
                .all(|level| level.groups.iter().all(|group| bindable(&group.material)))),
        "Incompatible forest layers"
    );
    Ok(())
}

/// Three texture planes, each tightly packed in layer then mip order.
#[cfg(all(
    target_os = "windows",
    target_arch = "x86_64",
    feature = "native-forest"
))]
pub(super) struct Material<'a> {
    pub key: &'a str,
    pub side: u32,
    pub mips: u32,
    pub layers: u32,
    pub colour: Vec<u8>,
    pub normals: Vec<u8>,
    pub packed: Vec<u8>,
    pub flags: [u8; 16],
}

#[cfg(all(
    target_os = "windows",
    target_arch = "x86_64",
    feature = "native-forest"
))]
pub(super) fn materials(
    pack: &Pack,
    lean: bool,
    mut upload: impl FnMut(Material<'_>) -> Result<()>,
) -> Result<()> {
    plans(pack, lean, |plan| {
        let top = plan.skip * plan.source.size.pow(2);
        let bytes_per_plane = (plan.source.plane_bytes() - top as usize) * plan.names.len();
        let mut planes = std::array::from_fn(|_| Vec::with_capacity(bytes_per_plane));
        plan.visit_mips(|_, plane, _, _, pixels| planes[plane].extend_from_slice(pixels))?;
        let [colour, normals, packed] = planes;
        upload(Material {
            key: plan.key(),
            side: plan.side(),
            mips: plan.mips(),
            layers: plan.layers(),
            colour,
            normals,
            packed,
            flags: plan.flags(),
        })
    })
}

/// Unpadded texture subresources in mip order, with one array layer.
pub(super) struct Image {
    pub size: [u32; 2],
    pub mips: u32,
    pub data: Vec<u8>,
}

pub(super) fn sky_data(site: &Site) -> Result<Image> {
    let probe = site
        .pack
        .index
        .skies
        .get(&site.scene.sky.probe)
        .context("Missing forest sky probe")?;
    Ok(Image {
        size: probe.size,
        mips: probe.levels(),
        data: site.pack.read(&probe.region)?,
    })
}

#[cfg(not(fir_creek_standalone))]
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

#[cfg(not(fir_creek_standalone))]
fn write_mip(
    queue: &Queue,
    texture: &Texture,
    level: u32,
    layer: u32,
    [width, height]: [u32; 2],
    pixels: &[u8],
) {
    queue.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: TextureAspect::All,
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
}

#[cfg(not(fir_creek_standalone))]
fn surface(gpu: &Gpu, layers: &BindGroupLayout, plan: &Plan<'_>) -> Result<(BindGroup, u64)> {
    let side = plan.side();
    let extent = Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: plan.layers(),
    };
    let dev = &gpu.device;
    let maps = [
        TextureFormat::Bc3RgbaUnormSrgb,
        TextureFormat::Bc5RgUnorm,
        TextureFormat::Bc3RgbaUnorm,
    ]
    .map(|format| texture(dev, extent, format, plan.mips()));
    let mut bytes = 0;
    plan.visit_mips(|layer, plane, level, side, pixels| {
        bytes += pixels.len() as u64;
        write_mip(&gpu.queue, &maps[plane], level, layer, [side, side], pixels);
    })?;
    let [colour, normals, packed] = maps.map(|texture| {
        texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        })
    });
    let info = dev.create_buffer_init(&BufferInitDescriptor {
        label: Some("Foliage flags"),
        contents: &plan.flags(),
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

#[cfg(not(fir_creek_standalone))]
fn upload_image(gpu: &Gpu, format: TextureFormat, image: &Image) -> TextureView {
    let [width, height] = image.size;
    let texture = texture(
        &gpu.device,
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        format,
        image.mips,
    );
    let mut rest = image.data.as_slice();
    for mip in 0..image.mips {
        let width = (width >> mip).max(1);
        let height = (height >> mip).max(1);
        let (pixels, tail) = rest.split_at((width * height * 4) as usize);
        write_mip(&gpu.queue, &texture, mip, 0, [width, height], pixels);
        rest = tail;
    }
    debug_assert!(rest.is_empty());
    texture.create_view(&Default::default())
}

#[cfg(not(fir_creek_standalone))]
pub struct Surfaces {
    pub maps: BTreeMap<String, BindGroup>,
    pub sky: TextureView,
    pub bytes: u64,
}

#[cfg(not(fir_creek_standalone))]
impl Surfaces {
    pub fn open(gpu: &Gpu, site: &Site, programs: &Programs) -> Result<Self> {
        let mut maps = BTreeMap::new();
        let mut bytes = 0;
        let mut queued = 0;
        plans(&site.pack, gpu.look.lean, |plan| {
            let (bind, n) = surface(gpu, &programs.layers, &plan)?;
            bytes += n;
            queued += n;
            if queued >= 32 << 20 {
                gpu.queue.submit([]);
                queued = 0;
            }
            maps.insert(plan.key().into(), bind);
            Ok(())
        })?;
        let image = sky_data(site)?;
        let sky = upload_image(gpu, TextureFormat::Rgb9e5Ufloat, &image);
        Ok(Self {
            maps,
            sky,
            bytes: bytes + image.data.len() as u64,
        })
    }
}

#[cfg(not(fir_creek_standalone))]
pub fn ambient(gpu: &Gpu, site: &Site) -> TextureView {
    upload_image(gpu, TextureFormat::Rgba8Unorm, &ambient_data(site))
}

pub(super) fn ambient_data(site: &Site) -> Image {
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
    Image {
        size: [N as u32; 2],
        mips: 1,
        data: field.into_flattened(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_planes_keep_order_and_exclude_the_skipped_mip() -> Result<()> {
        let source = Surface {
            size: 8,
            cutout: true,
            region: crate::forest_pack::Region {
                start: 0,
                length: 240,
                digest: String::new(),
            },
        };
        let mut data = Vec::new();
        for plane in 0_u8..3 {
            data.extend([plane; 64]);
            data.extend([plane + 3; 16]);
        }
        let mut planes = Vec::new();
        layer_mips(&source, 1, &data, |plane, mip, side, pixels| {
            assert_eq!((mip, side), (0, 4));
            planes.push((plane, pixels.to_vec()));
        })?;
        assert_eq!(
            planes,
            vec![(0, vec![3; 16]), (1, vec![4; 16]), (2, vec![5; 16])]
        );
        assert!(layer_mips(&source, 0, &data[..239], |_, _, _, _| {}).is_err());
        data.push(0);
        assert!(layer_mips(&source, 0, &data, |_, _, _, _| {}).is_err());
        Ok(())
    }
}

use crate::{DIM, forest_pack, hash};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

pub(super) const WIND_SIZE: [u32; 3] = [32, 8, 32];
pub(super) const CAMERA_BYTES: usize = 432;
pub(super) const INSTANCE_BYTES: usize = 64;
pub(super) const FIRST_INSTANCE: u32 = 1;

#[derive(Clone, Copy)]
pub(super) enum Detail {
    Full,
    Lean,
}

impl Detail {
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Lean => "lean",
        }
    }
    pub fn anisotropy(self) -> u32 {
        match self {
            Self::Full => 8,
            Self::Lean => 2,
        }
    }
    fn skip(self) -> u32 {
        u32::from(matches!(self, Self::Lean))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Wind {
    Calm,
    Gust,
}

impl Wind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Gust => "gust",
        }
    }
}

pub(super) struct Input<'a> {
    pub vertices: &'a [u8],
    pub indices: &'a [u8],
    pub instances: &'a [u8],
    pub camera: &'a [u8],
    pub wind: &'a [u8],
    pub colour: &'a [u8],
    pub side: u32,
    pub mips: u32,
    pub anisotropy: u32,
}

pub(super) struct Workload {
    geometry: Vec<u8>,
    vertex_bytes: usize,
    instances: Vec<u8>,
    camera: Vec<u8>,
    calm: Vec<u8>,
    gust: Vec<u8>,
    colour: Vec<u8>,
    side: u32,
    levels: u32,
    pub identity: Value,
}

impl Workload {
    pub fn open(path: &Path) -> Result<Self> {
        let pack = forest_pack::Pack::open(path)?;
        let page = pack
            .index
            .models
            .get("fir-0")
            .and_then(|model| model.levels.get(1))
            .context("Pack is missing fir-0 mesh level 1")?;
        let group = page
            .groups
            .get(3)
            .context("Pack is missing fir-0 level 1 group 3")?;
        ensure!(
            group.material == "sprays",
            "The selected mesh group is not the Fir Creek sprays material"
        );
        let page_bytes = pack.geometry(page)?;
        let start: usize = page.groups[..3].iter().map(forest_pack::Group::bytes).sum();
        let geometry = page_bytes[start..start + group.bytes()].to_vec();
        let vertex_bytes = group.vertices as usize * forest_pack::STRIDE;
        let surface = pack
            .index
            .materials
            .get(&group.material)
            .context("Pack is missing the sprays material")?;
        ensure!(
            surface.cutout && surface.size == 2048,
            "The sprays material must be a 2048-pixel cutout"
        );
        let planes = pack.read(&surface.region)?;
        let colour = planes[..surface.plane_bytes()].to_vec();
        let (instances, camera, framing) = view(&geometry[..vertex_bytes]);
        let (calm, gust) = (wind(false), wind(true));
        let identity = json!({
            "directory_sha256":pack.digest,
            "mesh":{"model":"fir-0","level":1,"group":3,"material":group.material,
                "page_sha256":page.decoded_digest(),"vertex_count":group.vertices,"index_count":group.indices,
                "vertex_stride":forest_pack::STRIDE,"vertices_sha256":hash(&geometry[..vertex_bytes]),
                "indices_sha256":hash(&geometry[vertex_bytes..])},
            "colour":{"format":"Bc3RgbaUnormSrgb","source_material_sha256":surface.region.digest,
                "full":{"side":surface.size,"mips":surface.levels(),"sha256":hash(&colour)},
                "lean":{"side":surface.size/2,"mips":surface.levels()-1,"sha256":hash(&colour[(surface.size*surface.size) as usize..])}},
            "camera":{"bytes":CAMERA_BYTES,"sha256":hash(&camera),"framing":framing},
            "instances":{"first":FIRST_INSTANCE,"stride":INSTANCE_BYTES,"sha256":hash(&instances)},
            "wind":{"size":WIND_SIZE,"format":"Rgba8Snorm","calm_sha256":hash(&calm),"gust_sha256":hash(&gust)},
        });
        Ok(Self {
            geometry,
            vertex_bytes,
            instances,
            camera,
            calm,
            gust,
            colour,
            side: surface.size,
            levels: surface.levels(),
            identity,
        })
    }

    pub fn input(&self, detail: Detail, wind: Wind) -> Input<'_> {
        let (vertices, indices) = self.geometry.split_at(self.vertex_bytes);
        let offset = detail.skip() as usize * (self.side * self.side) as usize;
        Input {
            vertices,
            indices,
            instances: &self.instances,
            camera: &self.camera,
            wind: match wind {
                Wind::Calm => &self.calm,
                Wind::Gust => &self.gust,
            },
            colour: &self.colour[offset..],
            side: self.side >> detail.skip(),
            mips: self.levels - detail.skip(),
            anisotropy: detail.anisotropy(),
        }
    }
}

fn view(vertices: &[u8]) -> (Vec<u8>, Vec<u8>, Value) {
    let x = [0.93, 0.07, 0.20, 1.3];
    let y = [0.12, 1.08, 0.05, 0.6];
    let z = [-0.29, 0.03, 0.79, -1.9];
    let dummy = [[0.0; 4]; 4];
    let tree = [x, y, z, [1.0, 1.0, 1.0, 2.0]]; // Fir Creek mature fir kind.
    let instances = bytes(dummy.into_iter().chain(tree).flatten());

    let sun = normalized([0.44, 0.81, -0.39]);
    let sx = normalized(cross([0., 1., 0.], sun));
    let sy = normalized(cross(sun, sx));
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for vertex in vertices.as_chunks::<{ forest_pack::STRIDE }>().0 {
        let xyz = [0, 4, 8]
            .map(|offset| f32::from_le_bytes(vertex[offset..offset + 4].try_into().unwrap()));
        let p = [0, 1, 2]
            .map(|i| x[i] * xyz[0] + y[i] * xyz[1] + z[i] * xyz[2] + [x[3], y[3], z[3]][i]);
        let projected = [dot(p, sx), dot(p, sy)];
        for i in 0..2 {
            min[i] = min[i].min(projected[i]);
            max[i] = max[i].max(projected[i]);
        }
    }
    let center = [0, 1].map(|i| (min[i] + max[i]) * 0.5);
    // Keep space for the gust without shrinking the silhouette to a small test patch.
    let radius = (max[0] - min[0]).max(max[1] - min[1]) * 0.56 + 0.35;
    let mut camera = [[0.0_f32; 4]; CAMERA_BYTES / 16];
    camera[4] = [x[3], 5.0, z[3], 0.0]; // focus
    camera[5] = [sun[0], sun[1], sun[2], 0.0];
    camera[7] = [0.71, 1.0, 0.0, 0.0]; // tick time, first sun shadow projection
    camera[13] = [sx[0], sx[1], sx[2], 0.0];
    camera[14] = [sy[0], sy[1], sy[2], 0.0];
    camera[15] = [center[0], center[1], radius, 2.0 * radius / DIM as f32];
    let framing = json!({"sun":sun,"axis_x":sx,"axis_y":sy,"projected_min":min,"projected_max":max,"center":center,"radius":radius});
    (instances, bytes(camera.into_iter().flatten()), framing)
}

fn bytes(values: impl Iterator<Item = f32>) -> Vec<u8> {
    values.flat_map(f32::to_le_bytes).collect()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalized(v: [f32; 3]) -> [f32; 3] {
    let scale = dot(v, v).sqrt().recip();
    v.map(|x| x * scale)
}

fn wind(gust: bool) -> Vec<u8> {
    let [w, h, d] = WIND_SIZE.map(|value| value as i32);
    let mut data = vec![0; (4 * w * h * d) as usize];
    if gust {
        for z in 0..d {
            for y in 0..h {
                for x in 0..w {
                    let i = (4 * ((z * h + y) * w + x)) as usize;
                    let texel = [
                        48 + x - 2 * y,
                        -22 + 4 * y + z / 2,
                        -55 + z - x / 3,
                        14 + 2 * y + x - z,
                    ];
                    data[i..i + 4].copy_from_slice(&texel.map(|v| v as i8 as u8));
                }
            }
        }
    }
    data
}

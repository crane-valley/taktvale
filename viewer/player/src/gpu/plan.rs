use super::{
    api::{self, *},
    layout::Globals,
};
use crate::{
    look::Look,
    wind::{LAYERS, SIDE},
};
use std::result::Result;
use taktvale_client::{
    Failure,
    frame::{Blob, Clear, Graph, Ledger, PassId, Plan, TextureInfo},
};

pub const DEPTH: Format = Format::D32Float;

pub struct Stream {
    name: &'static str,
    uses: BufferUse,
    size: u64,
    pub buffer: Buffer,
}

impl Stream {
    pub fn new(
        device: &mut impl Device,
        name: &'static str,
        uses: BufferUse,
        size: u64,
    ) -> api::Result<Self> {
        let buffer = device.create_buffer(&BufferDesc { name, size, uses })?;
        Ok(Self {
            name,
            uses,
            size,
            buffer,
        })
    }
    pub fn whole(&self) -> (Buffer, u64) {
        (self.buffer, self.size)
    }
    pub fn fit(
        &mut self,
        device: &mut impl Device,
        ledger: &mut Ledger,
        bytes: usize,
    ) -> api::Result<bool> {
        let bytes = bytes as u64;
        if bytes <= self.size {
            return Ok(false);
        }
        let larger = Self::new(device, self.name, self.uses, bytes.next_power_of_two())?;
        ledger.add_buffer(larger.buffer);
        let old = std::mem::replace(self, larger);
        ledger.forget_buffer(old.buffer);
        device.destroy_buffer(old.buffer)?;
        Ok(true)
    }
}

pub struct Streams {
    pub globals: Stream,
    pub joints: Stream,
    pub tiles: Stream,
    pub posed: Stream,
    pub actors: Stream,
    pub puffs: Stream,
    pub marks: Stream,
}

impl Streams {
    pub fn new(device: &mut impl Device, ledger: &mut Ledger) -> api::Result<Self> {
        let uploaded = |uses: BufferUse| uses | BufferUse::COPY_TARGET;
        let mut make = |name, uses, size| {
            let stream = Stream::new(device, name, uses, size)?;
            ledger.add_buffer(stream.buffer);
            Ok(stream)
        };
        let constant = uploaded(BufferUse::CONSTANT);
        let storage = uploaded(BufferUse::STORAGE);
        let vertex = uploaded(BufferUse::VERTEX);
        let posed = BufferUse::STORAGE_WRITE | BufferUse::VERTEX;
        Ok(Self {
            globals: make("globals", constant, Globals::LAYOUT.bytes.into())?,
            joints: make("joints", storage, 1 << 14)?,
            tiles: make("tiles", storage, 1 << 12)?,
            posed: make("posed", posed, 1 << 20)?,
            actors: make("actors", vertex, 1 << 18)?,
            puffs: make("puffs", vertex, 1 << 16)?,
            marks: make("marks", vertex, 1 << 18)?,
        })
    }
}

pub const AIR: TextureDesc<'static> = TextureDesc {
    shape: Shape::Volume { depth: SIDE as u32 },
    ..TextureDesc::flat(
        "air",
        Format::Rgba8Snorm,
        [SIDE as u32, LAYERS as u32],
        TextureUse::SAMPLED.with(TextureUse::COPY_TARGET),
    )
};

pub struct Maps {
    pub air: Texture,
    pub still: (Texture, TextureDesc<'static>),
    pub live: (Texture, TextureDesc<'static>),
}

impl Maps {
    pub fn new(device: &mut impl Device, ledger: &mut Ledger, lamp_side: u32) -> api::Result<Self> {
        let air = device.create_texture(&AIR)?;
        ledger.add_texture(air, &AIR);
        let mut cube = |name, uses| {
            let desc = TextureDesc {
                shape: Shape::Cube,
                layers: 6,
                ..TextureDesc::flat(name, DEPTH, [lamp_side.max(1); 2], uses)
            };
            let texture = device.create_texture(&desc)?;
            ledger.add_texture(texture, &desc);
            Ok((texture, desc))
        };
        let drawn = TextureUse::DEPTH;
        Ok(Self {
            air,
            still: cube("still lamp map", drawn | TextureUse::COPY_SOURCE)?,
            live: cube(
                "lamp map",
                drawn | TextureUse::COPY_TARGET | TextureUse::SAMPLED,
            )?,
        })
    }
}

pub struct Passes {
    pub upload: PassId,
    pub air: PassId,
    pub pose: PassId,
    pub sun: PassId,
    pub still: [PassId; 6],
    pub settle: PassId,
    pub live: [PassId; 6],
    pub world: PassId,
    pub window: Option<PassId>,
}

#[derive(Clone, Copy)]
pub struct Blobs {
    pub joints: Blob,
    pub tiles: Blob,
    pub posed: Blob,
    pub actors: Blob,
    pub puffs: Blob,
    pub marks: Blob,
}

pub struct Course {
    pub plan: Plan,
    pub blobs: Blobs,
    pub passes: Passes,
    pub sun_map: Texture,
    pub scene: Option<Texture>,
}

pub fn course(
    device: &mut impl Device,
    streams: &Streams,
    maps: &Maps,
    surface: Surface,
    look: Look,
) -> Result<Course, Failure> {
    let info = device.surface(surface)?;
    let mut g = Graph::new();

    let upload = g.copies("upload", "frame data");
    let mut sent = |stream: &Stream| {
        let blob = g.buffer(stream.name, stream.buffer);
        g.write_buffer(upload, blob)
    };
    let globals = sent(&streams.globals);
    let joints = sent(&streams.joints);
    let tiles = sent(&streams.tiles);
    let actors = sent(&streams.actors);
    let puffs = sent(&streams.puffs);
    let marks = sent(&streams.marks);

    let air_pass = g.copies("upload", "wind");
    g.optional(air_pass);
    let air = g.kept(maps.air, &AIR, None);
    let air = g.copy_into(air_pass, air);

    let pose = g.compute("pose", "articulate");
    g.optional(pose);
    g.read_buffer(pose, joints, Access::STORAGE_COMPUTE);
    g.read_buffer(pose, tiles, Access::STORAGE_COMPUTE);
    let posed = g.buffer(streams.posed.name, streams.posed.buffer);
    let posed = g.write_storage(pose, posed);

    let sun = g.raster("sun", "sun map");
    let side = look.shadow();
    let sun_map = g.transient("sun map", TextureInfo::new(DEPTH, [side; 2]));
    let sun_map = g.depth(sun, sun_map, 0, Load::Clear(0.));

    let first = Some(Clear::Depth(0.));
    let mut still_map = g.kept(maps.still.0, &maps.still.1, first);
    let still = std::array::from_fn(|face| {
        let pass = g.raster("lamp", &format!("still lamp face {face}"));
        g.optional(pass);
        still_map = g.depth(pass, still_map, face as u32, Load::Clear(0.));
        pass
    });
    let settle = g.copies("lamp", "still lamp map");
    g.optional(settle);
    g.copy_from(settle, still_map);
    let live_map = g.kept(maps.live.0, &maps.live.1, first);
    let mut live_map = g.copy_into(settle, live_map);
    let live = std::array::from_fn(|face| {
        let pass = g.raster("lamp", &format!("lamp face {face}"));
        g.optional(pass);
        live_map = g.depth(pass, live_map, face as u32, Load::Keep);
        g.read_buffer(pass, actors, Access::VERTEX);
        g.read_buffer(pass, posed, Access::VERTEX);
        pass
    });

    let world = g.raster("world", "world");
    let window = g.surface("window", surface, info);
    let clear = Load::Clear([0., 0., 0., 1.]);
    let samples = look.samples();
    let sampled = |format| TextureInfo {
        samples,
        ..TextureInfo::new(format, info.size)
    };
    let shown = if samples > 1 {
        let image = g.transient("samples", sampled(info.format));
        let scene = g.transient("scene", TextureInfo::new(info.format, info.size));
        let (_, scene) = g.color_resolved(world, image, clear, scene);
        let pass = g.raster("world", "window");
        g.sample(pass, scene, Stages::FRAGMENT);
        g.color(pass, window, Load::Undefined);
        Some((pass, scene))
    } else {
        g.color(world, window, clear);
        None
    };
    let depth = g.transient("depth", sampled(DEPTH));
    g.depth(world, depth, 0, Load::Clear(0.));
    g.sample(world, sun_map, Stages::FRAGMENT);
    g.sample(world, live_map, Stages::FRAGMENT);
    g.read_buffer(world, puffs, Access::VERTEX);
    g.read_buffer(world, marks, Access::VERTEX);
    for pass in [sun, world] {
        g.read_buffer(pass, globals, Access::CONSTANT);
        g.sample(pass, air, Stages::VERTEX);
        g.read_buffer(pass, actors, Access::VERTEX);
        g.read_buffer(pass, posed, Access::VERTEX);
    }

    let plan = Plan::compile(g, device)?;
    let sun_map = plan.texture(sun_map, 0)?;
    let scene = shown.map(|(_, scene)| plan.texture(scene, 0)).transpose()?;
    Ok(Course {
        plan,
        blobs: Blobs {
            joints,
            tiles,
            posed,
            actors,
            puffs,
            marks,
        },
        passes: Passes {
            upload,
            air: air_pass,
            pose,
            sun,
            still,
            settle,
            live,
            world,
            window: shown.map(|s| s.0),
        },
        sun_map,
        scene,
    })
}

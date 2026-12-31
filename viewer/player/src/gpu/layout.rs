use super::{
    api::{
        Attribute, Binding, Compare, Dimension, DrawData, Filter, Sample, SamplerDesc, Slot,
        Stages, VertexFormat,
    },
    kit,
};

kit::rows! {
    pub struct Globals {
        clip: [[f32; 4]; 4],
        sun_clip: [[f32; 4]; 4],
        eye_seconds: [f32; 4],
        sunward_offset: [f32; 4],
        sunlight_bias: [f32; 4],
        sky: [f32; 4],
        ground: [f32; 4],
        mist_density: [f32; 4],
        size_sun_side: [f32; 4],
        air_origin: [f32; 4],
        focus_cutaway: [f32; 4],
        depth_only: [f32; 4],
        lamp_reach: [f32; 4],
        lamp_light_texel: [f32; 4],
        lamp_falloff_spread: [f32; 4],
        feet: [[f32; 4]; 4],
        fill_at: [[f32; 4]; 4],
        fill_light: [[f32; 4]; 4],
    }
    pub struct Caster {
        clip: [[f32; 4]; 4],
        skipped: [f32; 4],
    }
    pub struct Extent {
        size: [f32; 4],
    }
}

pub type Named = (&'static str, Slot);

const fn data(bytes: u32) -> DrawData {
    DrawData::Inline {
        bytes,
        stages: Stages::VERTEX,
    }
}
pub const CASTER: DrawData = data(Caster::LAYOUT.bytes);
pub const EXTENT: DrawData = data(Extent::LAYOUT.bytes);

const fn sampled(dimension: Dimension, sample: Sample) -> Binding {
    Binding::Sampled { dimension, sample }
}
pub const GLOBALS: [Named; 3] = [
    (
        "globals",
        Slot::new(
            0,
            Stages::GRAPHICS,
            Binding::Constant {
                size: Globals::LAYOUT.bytes,
            },
        ),
    ),
    (
        "air",
        Slot::new(0, Stages::VERTEX, sampled(Dimension::D3, Sample::Filtered)),
    ),
    (
        "between_cells",
        Slot::new(0, Stages::VERTEX, Binding::Sampler(SamplerDesc::LINEAR)),
    ),
];
pub const SHADOWS: [Named; 3] = [
    (
        "sun_map",
        Slot::new(0, Stages::FRAGMENT, sampled(Dimension::D2, Sample::Depth)),
    ),
    (
        "lamp_map",
        Slot::new(1, Stages::FRAGMENT, sampled(Dimension::Cube, Sample::Depth)),
    ),
    (
        "nearer",
        Slot::new(
            0,
            Stages::FRAGMENT,
            Binding::Sampler(SamplerDesc {
                filter: Filter::Linear,
                compare: Some(Compare::GreaterEqual),
                ..SamplerDesc::POINT
            }),
        ),
    ),
];

pub const SCENE: [Named; 1] = [(
    "scene",
    Slot::new(0, Stages::FRAGMENT, sampled(Dimension::D2, Sample::Float)),
)];

const fn storage(register: u8, stride: u32) -> Slot {
    Slot::new(register, Stages::COMPUTE, Binding::Storage { stride })
}
pub const RIG: [Named; 4] = [
    ("book", storage(0, 4)),
    ("joints", storage(1, 112)),
    ("tiles", storage(2, 4)),
    (
        "posed",
        Slot::new(0, Stages::COMPUTE, Binding::StorageWrite { stride: 4 }),
    ),
];
pub const TILE: [u32; 3] = [128, 1, 1];

pub const VERTEX: u32 = 40;
const POSITION: Attribute = Attribute {
    location: 0,
    offset: 0,
    format: VertexFormat::F32x3,
};
const MATERIAL: Attribute = Attribute {
    location: 3,
    offset: 36,
    format: VertexFormat::F32,
};
pub const DRAWN: [Attribute; 4] = [
    POSITION,
    Attribute {
        location: 1,
        offset: 12,
        format: VertexFormat::F32x3,
    },
    Attribute {
        location: 2,
        offset: 24,
        format: VertexFormat::F32x3,
    },
    MATERIAL,
];
pub const CASTING: [Attribute; 2] = [POSITION, MATERIAL];

pub const PLACE: u32 = 36;
pub const PLACING: [Attribute; 2] = [
    Attribute {
        location: 4,
        offset: 0,
        format: VertexFormat::F32x4,
    },
    Attribute {
        location: 5,
        offset: 16,
        format: VertexFormat::F32x4,
    },
];
pub const PLACED: [Attribute; 3] = [
    PLACING[0],
    PLACING[1],
    Attribute {
        location: 6,
        offset: 32,
        format: VertexFormat::Unorm8x4,
    },
];

pub const MARK: u32 = 24;
pub const MARKED: [Attribute; 2] = [
    Attribute {
        location: 0,
        offset: 0,
        format: VertexFormat::F32x2,
    },
    Attribute {
        location: 1,
        offset: 8,
        format: VertexFormat::F32x4,
    },
];

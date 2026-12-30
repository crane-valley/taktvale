use crate::{
    gpu::{
        Address, Attribute, Binding, Dimension, DrawData, Sample, SamplerDesc, Slot, Stages,
        VertexFormat,
    },
    kit,
};

kit::rows! {
    pub struct Look {
        clip: [[f32; 4]; 4],
        eye: [f32; 4],
        tint: [f32; 4],
        size: [f32; 4],
    }
}

pub const LOOK: DrawData = DrawData::Inline {
    bytes: Look::LAYOUT.bytes,
    stages: Stages::GRAPHICS,
};
pub const ALBEDO: [(&str, Slot); 2] = [
    (
        "albedo",
        Slot::new(
            0,
            Stages::FRAGMENT,
            Binding::Sampled {
                dimension: Dimension::D2,
                sample: Sample::Filtered,
            },
        ),
    ),
    (
        "between_texels",
        Slot::new(
            0,
            Stages::FRAGMENT,
            Binding::Sampler(SamplerDesc {
                address: Address::Repeat,
                ..SamplerDesc::LINEAR
            }),
        ),
    ),
];

const fn attribute(location: u32, offset: u32, format: VertexFormat) -> Attribute {
    Attribute {
        location,
        offset,
        format,
    }
}
const POSITION: Attribute = attribute(0, 0, VertexFormat::F32x3);
const NORMAL: Attribute = attribute(1, 12, VertexFormat::F32x3);
pub const SOLID: [Attribute; 3] = [POSITION, NORMAL, attribute(2, 24, VertexFormat::F32x3)];
pub const TEXTURED: [Attribute; 3] = [POSITION, NORMAL, attribute(2, 24, VertexFormat::F32x2)];
pub const MARKED: [Attribute; 2] = [
    attribute(0, 0, VertexFormat::F32x2),
    attribute(1, 8, VertexFormat::F32x4),
];

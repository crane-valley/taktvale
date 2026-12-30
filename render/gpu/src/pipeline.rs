use crate::{
    Binding, Compare, DrawData, Error, Format, FormatUse, Result, Signature, Slot, StageCount,
    Stages, Support, resource, within,
};

flags!(ShaderFeatures: u8 {
    /// Votes, ballots and arithmetic across the threads that run together. Only
    /// the compute stage has them.
    SUBGROUPS = 1,
    /// 16 bit floats and integers, in arithmetic and in storage buffers.
    SHORT = 1 << 1,
    /// 64 bit integers.
    LONG = 1 << 2,
});

#[derive(Clone, Copy, Debug)]
pub struct Shader<'a> {
    pub name: &'a str,
    pub code: &'a [u8],
    pub needs: ShaderFeatures,
}

impl Shader<'_> {
    fn check(&self, stage: Stages, support: &Support) -> Result<()> {
        if self.needs.contains(ShaderFeatures::SUBGROUPS) && stage != Stages::COMPUTE {
            let why = "only the compute stage has subgroups";
            return Err(Error::invalid(why).at(self.name));
        }
        let missing = self.needs.without(support.caps.shaders);
        if !missing.is_empty() {
            return Err(Error::unsupported(format!("{missing:?}")).at(self.name));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VertexFormat {
    F32,
    F32x2,
    F32x3,
    F32x4,
    U32,
    U8x4,
    Unorm8x4,
    Snorm8x4,
    Snorm16x4,
}

impl VertexFormat {
    pub const fn bytes(self) -> u32 {
        match self {
            Self::F32 | Self::U32 | Self::U8x4 | Self::Unorm8x4 | Self::Snorm8x4 => 4,
            Self::F32x2 | Self::Snorm16x4 => 8,
            Self::F32x3 => 12,
            Self::F32x4 => 16,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Attribute {
    pub location: u32,
    pub offset: u32,
    pub format: VertexFormat,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rate {
    Vertex,
    Instance,
}

#[derive(Clone, Copy, Debug)]
pub struct VertexStream<'a> {
    pub stride: u32,
    pub rate: Rate,
    pub attributes: &'a [Attribute],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Topology {
    Triangles,
    /// No index of a strip is the largest one, because Metal always starts a
    /// new strip there.
    TriangleStrip,
}

/// Front faces wind counterclockwise on screen, with y up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cull {
    None,
    Front,
    Back,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DepthState {
    pub compare: Compare,
    pub write: bool,
    /// Constant and slope bias in units of the depth format. Positive moves
    /// toward the near plane.
    pub bias: (i32, f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Factor {
    Zero,
    One,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlendOp {
    Add { src: Factor, dst: Factor },
    Min,
    Max,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Blend {
    pub color: BlendOp,
    pub alpha: BlendOp,
}

/// The attachments of a pass as its graph knows them. A pipeline fits every
/// pass with an equal one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Outputs {
    pub colors: Vec<Format>,
    pub depth: Option<Format>,
    pub samples: u32,
    pub inputs: Vec<Option<Format>>,
}

#[derive(Clone, Copy, Debug)]
pub struct PipelineDesc<'a> {
    pub name: &'a str,
    pub signature: Signature,
    pub vertex: Shader<'a>,
    pub fragment: Option<Shader<'a>>,
    pub streams: &'a [VertexStream<'a>],
    pub topology: Topology,
    pub cull: Cull,
    pub outputs: &'a Outputs,
    pub blends: &'a [Option<Blend>],
    /// `None` neither tests nor writes the depth of the pass.
    pub depth: Option<DepthState>,
}

impl PipelineDesc<'_> {
    pub fn check_shaders(&self, support: &Support) -> Result<()> {
        let place = |e: Error| e.at(self.name);
        self.vertex.check(Stages::VERTEX, support).map_err(place)?;
        let fragment = self.fragment.iter();
        for f in fragment {
            f.check(Stages::FRAGMENT, support).map_err(place)?
        }
        Ok(())
    }
    pub fn check<'s>(
        &self,
        slots: impl Iterator<Item = &'s Slot> + Clone,
        data: DrawData,
        support: &Support,
    ) -> Result<()> {
        self.check_shaders(support)?;
        let l = &support.limits;
        let place = |e: Error| e.at(self.name);
        let o = self.outputs;
        within(
            "color_attachments",
            o.colors.len() as u64,
            l.color_attachments as u64,
        )
        .map_err(place)?;
        let bytes: u32 = o.colors.iter().map(|c| c.block_bytes()).sum();
        within("color_bytes", bytes as u64, l.color_bytes as u64).map_err(place)?;
        if o.colors.len() != self.blends.len() {
            return Err(place(Error::invalid("every colour needs a blend entry")));
        }
        for (&format, blend) in o.colors.iter().zip(self.blends) {
            let need = if blend.is_some() {
                FormatUse::COLOR | FormatUse::BLEND
            } else {
                FormatUse::COLOR
            };
            if !support.formats.allows(format, need) {
                let why = format!("{format:?} as {need:?}");
                return Err(place(Error::unsupported(why)));
            }
        }
        if let Some(format) = o.depth
            && !support.formats.allows(format, FormatUse::DEPTH)
        {
            let why = format!("{format:?} as a depth attachment");
            return Err(place(Error::unsupported(why)));
        }
        if self.depth.is_some() && o.depth.is_none() {
            return Err(place(Error::invalid("the pass has no depth to test")));
        }
        resource::check_samples(o.samples, support).map_err(place)?;
        let mut formats = o.colors.iter().copied().chain(o.depth);
        let single = |f: &Format| !support.formats.allows(*f, FormatUse::MULTISAMPLE);
        if o.samples > 1
            && let Some(format) = formats.find(single)
        {
            let why = format!("{format:?} with {} samples", o.samples);
            return Err(place(Error::unsupported(why)));
        }
        if o.colors.is_empty() && o.depth.is_none() {
            return Err(place(Error::invalid("it writes nothing")));
        }
        if self.fragment.is_none() && !o.colors.is_empty() {
            return Err(place(Error::invalid(
                "colour attachments need a fragment shader",
            )));
        }
        within(
            "vertex_buffers",
            self.streams.len() as u64,
            l.vertex_buffers as u64,
        )
        .map_err(place)?;
        let attributes: Vec<&Attribute> = self.streams.iter().flat_map(|s| s.attributes).collect();
        within(
            "vertex_attributes",
            attributes.len() as u64,
            l.vertex_attributes as u64,
        )
        .map_err(place)?;
        for (i, a) in attributes.iter().enumerate() {
            within(
                "vertex_attributes",
                a.location as u64 + 1,
                l.vertex_attributes as u64,
            )
            .map_err(place)?;
            if attributes[..i].iter().any(|b| b.location == a.location) {
                return Err(place(Error::invalid(format!(
                    "location {} used twice",
                    a.location
                ))));
            }
        }
        for s in self.streams {
            within("vertex_stride", s.stride as u64, l.vertex_stride as u64).map_err(place)?;
            for a in s.attributes {
                within("vertex_offset", a.offset as u64, l.vertex_offset as u64).map_err(place)?;
                if a.offset % 4 != 0 || s.stride % 4 != 0 || a.offset + a.format.bytes() > s.stride
                {
                    return Err(place(Error::invalid(format!(
                        "attribute {} does not fit its stream",
                        a.location
                    ))));
                }
            }
        }
        for slot in slots.clone() {
            if let Binding::PixelInput { input, .. } = slot.binding
                && !matches!(o.inputs.get(input as usize), Some(Some(_)))
            {
                return Err(place(Error::invalid(format!(
                    "pixel input {input} is not among its input formats"
                ))));
            }
        }
        StageCount::of(Stages::VERTEX, slots.clone(), data)
            .check(0, support)
            .map_err(|e| place(e.at("vertex")))?;
        StageCount::of(Stages::FRAGMENT, slots, data)
            .check(o.colors.len() as u32, support)
            .map_err(|e| place(e.at("fragment")))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ComputePipelineDesc<'a> {
    pub name: &'a str,
    pub signature: Signature,
    pub shader: Shader<'a>,
    pub group_size: [u32; 3],
}

impl ComputePipelineDesc<'_> {
    pub fn check_shaders(&self, support: &Support) -> Result<()> {
        let shader = self.shader.check(Stages::COMPUTE, support);
        shader.map_err(|e| e.at(self.name))
    }
    pub fn check<'s>(
        &self,
        slots: impl Iterator<Item = &'s Slot> + Clone,
        data: DrawData,
        support: &Support,
    ) -> Result<()> {
        self.check_shaders(support)?;
        let l = &support.limits;
        let place = |e: Error| e.at(self.name);
        for (side, max) in self.group_size.into_iter().zip(l.compute_group_size) {
            within("compute_group_size", side as u64, max as u64).map_err(place)?
        }
        let threads = self.group_size.iter().map(|&s| s as u64).product();
        within("compute_threads", threads, l.compute_threads as u64).map_err(place)?;
        if threads == 0 {
            return Err(place(Error::invalid("a compute group needs threads")));
        }
        StageCount::of(Stages::COMPUTE, slots, data)
            .check(0, support)
            .map_err(place)
    }
}

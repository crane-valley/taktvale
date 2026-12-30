use taktvale_gpu::{
    Attribute, Binding, Class, Dimension, DrawData, Format, FormatClass, GROUPS, Sample,
    ShaderFeatures, Slot, Stages, VertexFormat,
};
use taktvale_kit::layout::Layout;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Form {
    #[default]
    Dxil,
    Spirv,
}

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Constant {
        bytes: u32,
    },
    /// Per-draw data outside of the groups. Only SPIR-V tells it apart.
    Inline {
        bytes: u32,
    },
    /// Only SPIR-V tells it from a texture.
    PixelInput {
        input: u32,
        sample: Option<Sample>,
    },
    Storage {
        stride: u32,
    },
    StorageWrite {
        stride: u32,
    },
    Sampled {
        dimension: Option<Dimension>,
        sample: Option<Sample>,
    },
    /// Only SPIR-V knows the format, and whether the shader reads it.
    TextureWrite {
        dimension: Option<Dimension>,
        sample: Option<Sample>,
        format: Option<Format>,
        read: bool,
    },
    Sampler {
        compare: bool,
    },
    Other,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub name: String,
    pub register: u32,
    pub space: u32,
    pub count: u32,
    pub what: What,
    pub fields: Vec<(String, u32, u32)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Input {
    pub semantic: String,
    pub index: u32,
    pub integer: bool,
    pub components: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Passed {
    pub name: String,
    pub location: u32,
    pub integer: bool,
    pub components: u32,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Interface {
    pub form: Form,
    pub resources: Vec<Found>,
    pub inputs: Vec<Input>,
    /// Empty for DXIL, whose stages meet by name when the pipeline is made.
    pub passed: Vec<Passed>,
    pub targets: u32,
    pub group_size: [u32; 3],
    /// DXIL reads a texture of another format than R32 through a binding that
    /// writes, and does not say which.
    pub reads_written: bool,
    pub needs: ShaderFeatures,
    pub requires: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub name: &'a str,
    pub group: u32,
    pub slot: Slot,
    pub layout: Option<Layout>,
}

#[derive(Clone, Copy, Debug)]
pub struct Expected<'a> {
    pub stage: Stages,
    pub slots: &'a [Wanted<'a>],
    pub data: Option<(Layout, DrawData)>,
    pub attributes: &'a [Attribute],
    pub targets: u32,
    pub group_size: Option<[u32; 3]>,
}

impl Found {
    fn class(&self) -> Option<Class> {
        Some(match self.what {
            What::Constant { .. } => Class::B,
            What::Storage { .. } | What::Sampled { .. } | What::PixelInput { .. } => Class::T,
            What::StorageWrite { .. } | What::TextureWrite { .. } => Class::U,
            What::Sampler { .. } => Class::S,
            What::Inline { .. } | What::Other => return None,
        })
    }
    fn fits(&self, binding: Binding, form: Form) -> bool {
        let values = |s| match s {
            Sample::Uint | Sample::Sint => s,
            _ => Sample::Float,
        };
        match (binding, &self.what) {
            (Binding::Constant { size }, What::Constant { bytes }) => size == *bytes,
            (Binding::Storage { stride: a }, What::Storage { stride: b }) => a == *b,
            (Binding::StorageWrite { stride: a }, What::StorageWrite { stride: b }) => a == *b,
            (
                Binding::Sampled { dimension, sample },
                What::Sampled {
                    dimension: d,
                    sample: s,
                },
            ) => (Some(dimension), Some(values(sample))) == (*d, *s),
            (
                Binding::PixelInput { sample, .. },
                What::Sampled {
                    dimension: d,
                    sample: s,
                },
            ) => form == Form::Dxil && (Some(Dimension::D2), Some(values(sample))) == (*d, *s),
            (
                Binding::PixelInput { input, sample },
                What::PixelInput {
                    input: i,
                    sample: s,
                },
            ) => (input as u32, Some(values(sample))) == (*i, *s),
            (
                Binding::TextureWrite {
                    dimension,
                    format,
                    read,
                },
                What::TextureWrite {
                    dimension: d,
                    sample: s,
                    format: f,
                    read: r,
                },
            ) => {
                let sample = match format.class() {
                    FormatClass::Uint => Sample::Uint,
                    FormatClass::Sint => Sample::Sint,
                    _ => Sample::Float,
                };
                (Some(dimension), Some(sample)) == (*d, *s)
                    && f.is_none_or(|f| f == format)
                    && (read || !r)
            }
            (Binding::Sampler(desc), What::Sampler { compare }) => {
                desc.compare.is_some() == *compare
            }
            _ => false,
        }
    }
    fn differs(&self, layout: &Layout) -> Option<String> {
        let ours = layout.fields.iter().map(|f| (f.name, f.offset, f.bytes));
        let theirs = self.fields.iter().map(|f| (&f.0[..], f.1, f.2));
        if ours.clone().eq(theirs.clone()) {
            return None;
        }
        let pair = ours.clone().zip(theirs.clone()).find(|(a, b)| a != b);
        Some(match pair {
            Some((a, b)) => format!("the program has {a:?} where the shader has {b:?}"),
            None => format!(
                "{} members, the shader has {}",
                ours.count(),
                theirs.count()
            ),
        })
    }
}

fn integer(format: VertexFormat) -> bool {
    matches!(format, VertexFormat::U32 | VertexFormat::U8x4)
}
fn components(format: VertexFormat) -> u32 {
    match format {
        VertexFormat::F32 | VertexFormat::U32 => 1,
        VertexFormat::F32x2 => 2,
        VertexFormat::F32x3 => 3,
        _ => 4,
    }
}

impl Interface {
    /// Every way in which the shader and the program disagree. A resource that
    /// only the program knows is none: the shader may not need it.
    pub fn compare(&self, expected: &Expected) -> Vec<String> {
        let mut wrong = vec![];
        for r in &self.resources {
            let place = format!("{} (register {}, space {})", r.name, r.register, r.space);
            if r.count != 1 {
                wrong.push(format!("{place} is an array of {}", r.count))
            }
            if r.space == GROUPS as u32 {
                let seen = |d: &(_, DrawData)| d.1.stages().contains(expected.stage);
                let data = match (&r.what, expected.data.filter(seen)) {
                    (What::Inline { bytes }, Some((layout, DrawData::Inline { .. }))) => {
                        Some((bytes, layout))
                    }
                    (What::Constant { bytes }, Some((layout, kind))) => {
                        let ranged = matches!(kind, DrawData::Range { .. });
                        (self.form == Form::Dxil || ranged).then_some((bytes, layout))
                    }
                    _ => None,
                };
                match data {
                    Some((bytes, layout)) if r.register == 0 => {
                        if *bytes != layout.bytes {
                            wrong.push(format!(
                                "{place} has {bytes} bytes, the program sends {}",
                                layout.bytes
                            ))
                        }
                        wrong.extend(r.differs(&layout).map(|w| format!("{place}: {w}")))
                    }
                    _ => wrong.push(format!("{place} is no per-draw data of the program")),
                }
                continue;
            }
            let wanted = expected.slots.iter().find(|w| {
                (
                    w.group,
                    w.slot.register as u32,
                    Some(w.slot.binding.class()),
                ) == (r.space, r.register, r.class())
            });
            let Some(wanted) = wanted else {
                wrong.push(format!("{place} is not bound"));
                continue;
            };
            if wanted.name.replace(' ', "_") != r.name {
                wrong.push(format!(
                    "{place} is called {:?} in the program",
                    wanted.name
                ))
            }
            if !wanted.slot.stages.contains(expected.stage) {
                wrong.push(format!("{place} is hidden from {:?}", expected.stage))
            }
            if !r.fits(wanted.slot.binding, self.form) {
                wrong.push(format!(
                    "{place} is {:?}, the program binds {:?}",
                    r.what, wanted.slot.binding
                ))
            }
            if let Some(layout) = &wanted.layout {
                wrong.extend(r.differs(layout).map(|w| format!("{place}: {w}")))
            }
        }
        for i in &self.inputs {
            let known = expected.attributes.iter().find(|a| a.location == i.index);
            let fits = |a: &Attribute| {
                integer(a.format) == i.integer && components(a.format) >= i.components
            };
            if i.semantic != "ATTR" || !known.is_some_and(fits) {
                wrong.push(format!(
                    "input {}{} with {} components, the program has {known:?}",
                    i.semantic, i.index, i.components
                ))
            }
        }
        let read = |a: &&Attribute| self.inputs.iter().any(|i| i.index == a.location);
        let idle = expected.attributes.iter().filter(|a| !read(a));
        wrong.extend(idle.map(|a| format!("attribute {} is never read", a.location)));
        if self.targets != expected.targets {
            wrong.push(format!(
                "it writes {} colours, the pass has {}",
                self.targets, expected.targets
            ))
        }
        if let Some(size) = expected.group_size
            && size != self.group_size
        {
            wrong.push(format!(
                "threads {:?}, the program says {size:?}",
                self.group_size
            ))
        }
        let read = |w: &&Wanted| {
            matches!(w.slot.binding, Binding::TextureWrite { read: true, .. })
                && w.slot.stages.contains(expected.stage)
        };
        if self.reads_written && !expected.slots.iter().any(|w| read(&w)) {
            wrong.push("it reads a texture that the program only lets it write".into())
        }
        wrong.extend(self.requires.iter().map(|r| format!("it needs {r}")));
        wrong
    }

    /// Whether the vertex stage gives a fragment stage what it takes, where the
    /// two meet by number, and nothing that a tile GPU would store in vain.
    pub fn feeds(&self, fragment: &Self) -> Vec<String> {
        let missing = |p: &&Passed| !self.passed.contains(p);
        let taken = |p: &Passed| fragment.passed.iter().any(|f| f.location == p.location);
        let vain = self.passed.iter().filter(|p| !taken(p));
        let vain = vain.map(|p| format!("the fragment stage never takes {p:?}"));
        let say = |p: &Passed| {
            let there = self.passed.iter().find(|v| v.location == p.location);
            format!("the fragment stage takes {p:?}, the vertex stage gives {there:?}")
        };
        let missing = fragment.passed.iter().filter(missing).map(say);
        missing.chain(vain).collect()
    }
}

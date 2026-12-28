use crate::check::{Form, Found, Input, Interface, Passed, What};
use std::collections::HashMap;
use taktvale_gpu::{Class, Dimension, Format, GROUPS, REGISTERS, Sample, ShaderFeatures, Stages};

pub type Result<T> = std::result::Result<T, String>;

const MAGIC: u32 = 0x0723_0203;
const NEWEST: u32 = 0x0001_0300;

/// What `VP_ANDROID_vulkan_profile_2022` promises, with the feature behind it.
/// The rest belongs to Vulkan itself.
pub(crate) const CAPABILITIES: [(u32, Option<&str>); 15] = [
    (0, None),
    (1, None),
    (22, Some("shaderInt16")),
    (28, Some("shaderUniformBufferArrayDynamicIndexing")),
    (29, Some("shaderSampledImageArrayDynamicIndexing")),
    (30, Some("shaderStorageBufferArrayDynamicIndexing")),
    (35, Some("sampleRateShading")),
    (40, None),
    (45, Some("imageCubeArray")),
    (50, None),
    (51, None),
    (52, Some("sampleRateShading")),
    (4427, Some("shaderDrawParameters")),
    (4441, Some("variablePointersStorageBuffer")),
    (4442, Some("variablePointers")),
];
const DECLARED: [(u32, ShaderFeatures); 8] = [
    (9, ShaderFeatures::SHORT),
    (22, ShaderFeatures::SHORT),
    (4433, ShaderFeatures::SHORT),
    (11, ShaderFeatures::LONG),
    (61, ShaderFeatures::SUBGROUPS),
    (62, ShaderFeatures::SUBGROUPS),
    (63, ShaderFeatures::SUBGROUPS),
    (64, ShaderFeatures::SUBGROUPS),
];
const EXTENSIONS: [&str; 4] = [
    "SPV_KHR_16bit_storage",
    "SPV_KHR_storage_buffer_storage_class",
    "SPV_KHR_shader_draw_parameters",
    "SPV_KHR_variable_pointers",
];

/// By the number that `OpTypeImage` has for it, from 1.
const IMAGES: [Option<Format>; 39] = {
    use Format::*;
    [
        Some(Rgba32Float),
        Some(Rgba16Float),
        Some(R32Float),
        Some(Rgba8Unorm),
        Some(Rgba8Snorm),
        Some(Rg32Float),
        Some(Rg16Float),
        Some(Rg11b10Float),
        Some(R16Float),
        Some(Rgba16Unorm),
        Some(Rgb10a2Unorm),
        Some(Rg16Unorm),
        Some(Rg8Unorm),
        Some(R16Unorm),
        Some(R8Unorm),
        Some(Rgba16Snorm),
        Some(Rg16Snorm),
        Some(Rg8Snorm),
        Some(R16Snorm),
        Some(R8Snorm),
        Some(Rgba32Sint),
        Some(Rgba16Sint),
        Some(Rgba8Sint),
        Some(R32Sint),
        Some(Rg32Sint),
        Some(Rg16Sint),
        Some(Rg8Sint),
        Some(R16Sint),
        Some(R8Sint),
        Some(Rgba32Uint),
        Some(Rgba16Uint),
        Some(Rgba8Uint),
        Some(R32Uint),
        Some(Rgb10a2Uint),
        Some(Rg32Uint),
        Some(Rg16Uint),
        Some(Rg8Uint),
        Some(R16Uint),
        Some(R8Uint),
    ]
};
const EXTENDED_IMAGES: u32 = 49;

mod decoration {
    pub const BLOCK: u32 = 2;
    pub const BUFFER_BLOCK: u32 = 3;
    pub const ARRAY_STRIDE: u32 = 6;
    pub const MATRIX_STRIDE: u32 = 7;
    pub const BUILT_IN: u32 = 11;
    pub const NON_WRITABLE: u32 = 24;
    pub const LOCATION: u32 = 30;
    pub const BINDING: u32 = 33;
    pub const SET: u32 = 34;
    pub const OFFSET: u32 = 35;
    pub const INPUT_INDEX: u32 = 43;
}
mod storage {
    pub const CONSTANT: u32 = 0;
    pub const INPUT: u32 = 1;
    pub const UNIFORM: u32 = 2;
    pub const OUTPUT: u32 = 3;
    pub const PUSH: u32 = 9;
    pub const BUFFER: u32 = 12;
}

#[derive(Clone, Debug)]
enum Type {
    Scalar {
        bytes: u32,
        kind: Sample,
    },
    Vector(u32, u32),
    Matrix,
    Array(u32, u32),
    Runtime(u32),
    Struct(Vec<u32>),
    Pointer(u32),
    Image {
        sampled: u32,
        dim: u32,
        arrayed: bool,
        multisampled: bool,
        stored: bool,
        format: u32,
    },
    Sampler,
}

struct Variable {
    id: u32,
    pointer: u32,
    class: u32,
}

#[derive(Default)]
struct Module {
    names: HashMap<u32, String>,
    members: HashMap<(u32, u32), String>,
    decorations: HashMap<(u32, Option<u32>, u32), u32>,
    types: HashMap<u32, Type>,
    constants: HashMap<u32, u32>,
    variables: Vec<Variable>,
    group_size: Option<[u32; 3]>,
    loaded: HashMap<u32, u32>,
    compares: [Vec<u32>; 2],
    reads: Vec<u32>,
}

fn text(words: &[u32]) -> (String, usize) {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let name = String::from_utf8_lossy(&bytes[..end]).into_owned();
    (name, end / 4 + 1)
}

fn numbered(name: &str) -> (&str, u32) {
    let semantic = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (semantic, name[semantic.len()..].parse().unwrap_or(0))
}

impl Module {
    fn decorated(&self, id: u32, what: u32) -> Option<u32> {
        self.decorations.get(&(id, None, what)).copied()
    }
    fn on_member(&self, id: u32, member: u32, what: u32) -> Option<u32> {
        self.decorations.get(&(id, Some(member), what)).copied()
    }
    fn name(&self, id: u32) -> String {
        self.names.get(&id).cloned().unwrap_or_default()
    }
    fn kind(&self, id: u32) -> Result<&Type> {
        self.types.get(&id).ok_or_else(|| format!("no type %{id}"))
    }
    fn behind(&self, pointer: u32) -> Result<u32> {
        match self.kind(pointer)? {
            Type::Pointer(to) => Ok(*to),
            other => Err(format!("{other:?} is no pointer")),
        }
    }

    fn bytes(&self, id: u32) -> Result<u32> {
        Ok(match self.kind(id)? {
            Type::Scalar { bytes, .. } => *bytes,
            Type::Vector(of, n) => self.bytes(*of)? * n,
            Type::Array(of, n) => {
                let last = n.checked_sub(1).ok_or("an array of nothing")?;
                let stride = self.decorated(id, decoration::ARRAY_STRIDE);
                let stride = stride.ok_or_else(|| format!("%{id} has no stride"))?;
                stride * last + self.bytes(*of)?
            }
            Type::Struct(members) => match members.last() {
                Some(last) => {
                    let at = self.on_member(id, members.len() as u32 - 1, decoration::OFFSET);
                    at.ok_or("a member without a place")? + self.bytes(*last)?
                }
                None => 0,
            },
            other => return Err(format!("{other:?} has no size")),
        })
    }
    fn fields(&self, id: u32) -> Result<Vec<(String, u32, u32)>> {
        let Type::Struct(members) = self.kind(id)? else {
            return Ok(vec![]);
        };
        let field = |(n, member): (u32, &u32)| {
            let name = self.members.get(&(id, n)).cloned().unwrap_or_default();
            if self.on_member(id, n, decoration::MATRIX_STRIDE).is_some() {
                return Err(format!("{name} is a matrix, whose order is easy to miss"));
            }
            let at = self
                .on_member(id, n, decoration::OFFSET)
                .ok_or_else(|| format!("{name} has no place"))?;
            Ok((name, at, self.bytes(*member)?))
        };
        (0..).zip(members).map(field).collect()
    }
    fn value(&self, id: u32) -> Result<(bool, u32)> {
        Ok(match self.kind(id)? {
            Type::Scalar { kind, .. } => (*kind != Sample::Float, 1),
            Type::Vector(of, n) => (self.value(*of)?.0, *n),
            other => return Err(format!("{other:?} between two stages")),
        })
    }

    fn resource(&self, v: &Variable) -> Result<Found> {
        let name = self.name(v.id);
        let to = self.behind(v.pointer)?;
        if v.class == storage::PUSH {
            return Ok(Found {
                name,
                register: 0,
                space: GROUPS as u32,
                count: 1,
                what: What::Inline {
                    bytes: self.bytes(to)?.next_multiple_of(16),
                },
                fields: self.fields(to)?,
            });
        }
        let (count, inner) = match self.kind(to)? {
            Type::Array(of, n) => (*n, *of),
            Type::Runtime(of) => (0, *of),
            _ => (1, to),
        };
        let mut fields = vec![];
        let what = match self.kind(inner)? {
            Type::Struct(members) => {
                let buffer = v.class == storage::BUFFER
                    || self.decorated(inner, decoration::BUFFER_BLOCK).is_some();
                if buffer {
                    let [array] = members[..] else {
                        return Err(format!("{name} is more than one array"));
                    };
                    let Type::Runtime(of) = *self.kind(array)? else {
                        return Err(format!("{name} is no array"));
                    };
                    let stride = self
                        .decorated(array, decoration::ARRAY_STRIDE)
                        .ok_or_else(|| format!("{name} has no stride"))?;
                    fields = self.fields(of)?;
                    let kept = self.decorated(v.id, decoration::NON_WRITABLE);
                    if kept
                        .or(self.on_member(inner, 0, decoration::NON_WRITABLE))
                        .is_some()
                    {
                        What::Storage { stride }
                    } else {
                        What::StorageWrite { stride }
                    }
                } else if self.decorated(inner, decoration::BLOCK).is_some() {
                    fields = self.fields(inner)?;
                    let bytes = self.bytes(inner)?.next_multiple_of(16);
                    What::Constant { bytes }
                } else {
                    What::Other
                }
            }
            Type::Image {
                sampled,
                dim,
                arrayed,
                multisampled,
                stored,
                format,
            } => {
                let sample = match self.kind(*sampled)? {
                    Type::Scalar { kind, .. } => Some(*kind),
                    _ => None,
                };
                if *dim == 6 {
                    let input = self
                        .decorated(v.id, decoration::INPUT_INDEX)
                        .ok_or_else(|| format!("{name} has no input number"))?;
                    What::PixelInput { input, sample }
                } else {
                    let dimension = match (dim, arrayed, multisampled) {
                        (1, false, false) => Some(Dimension::D2),
                        (1, true, false) => Some(Dimension::D2Array),
                        (3, false, false) => Some(Dimension::Cube),
                        (3, true, false) => Some(Dimension::CubeArray),
                        (2, false, false) => Some(Dimension::D3),
                        _ => None,
                    };
                    if *stored {
                        let known = format.checked_sub(1).and_then(|n| IMAGES.get(n as usize));
                        let known = known.copied().flatten();
                        let known = known.ok_or_else(|| {
                            format!("{} has no known image format", self.name(v.id))
                        })?;
                        What::TextureWrite {
                            dimension,
                            sample,
                            format: Some(known),
                            read: self.reads.contains(&v.id),
                        }
                    } else {
                        What::Sampled { dimension, sample }
                    }
                }
            }
            Type::Sampler => {
                let [compare, plain] = self.compares.each_ref().map(|s| s.contains(&v.id));
                if compare && plain {
                    return Err(format!("{name} is used with and without a comparison"));
                }
                What::Sampler { compare }
            }
            _ => What::Other,
        };
        let [binding, space] = [decoration::BINDING, decoration::SET].map(|what| {
            self.decorated(v.id, what)
                .ok_or_else(|| format!("{name} has no binding"))
        });
        let (binding, space) = (binding?, space?);
        let class = match what {
            What::Constant { .. } => Class::B,
            What::StorageWrite { .. } | What::TextureWrite { .. } => Class::U,
            What::Sampler { .. } => Class::S,
            _ => Class::T,
        };
        let register = binding
            .checked_sub(class.shift())
            .filter(|r| *r < REGISTERS as u32)
            .ok_or_else(|| format!("{name} has the binding {binding} of another class"))?;
        Ok(Found {
            name,
            register,
            space,
            count,
            what,
            fields,
        })
    }

    fn take(&mut self, op: u32, w: &[u32]) -> Result<()> {
        let at = |i: usize| w.get(i).copied().ok_or("an instruction is cut short");
        match op {
            5 => {
                self.names.insert(at(0)?, text(&w[1..]).0);
            }
            6 => {
                self.members.insert((at(0)?, at(1)?), text(&w[2..]).0);
            }
            16 if at(1)? == 17 => self.group_size = Some([at(2)?, at(3)?, at(4)?]),
            21 => {
                let kind = if at(2)? == 1 {
                    Sample::Sint
                } else {
                    Sample::Uint
                };
                let bytes = at(1)? / 8;
                self.types.insert(at(0)?, Type::Scalar { bytes, kind });
            }
            22 => {
                let (bytes, kind) = (at(1)? / 8, Sample::Float);
                self.types.insert(at(0)?, Type::Scalar { bytes, kind });
            }
            23 => {
                self.types.insert(at(0)?, Type::Vector(at(1)?, at(2)?));
            }
            24 => {
                self.types.insert(at(0)?, Type::Matrix);
            }
            25 => {
                let image = Type::Image {
                    sampled: at(1)?,
                    dim: at(2)?,
                    arrayed: at(4)? == 1,
                    multisampled: at(5)? == 1,
                    stored: at(6)? == 2,
                    format: at(7)?,
                };
                self.types.insert(at(0)?, image);
            }
            26 => {
                self.types.insert(at(0)?, Type::Sampler);
            }
            28 => {
                let n = self.constants.get(&at(2)?).copied();
                let n = n.ok_or("an array whose size is no constant")?;
                self.types.insert(at(0)?, Type::Array(at(1)?, n));
            }
            29 => {
                self.types.insert(at(0)?, Type::Runtime(at(1)?));
            }
            30 => {
                self.types.insert(at(0)?, Type::Struct(w[1..].to_vec()));
            }
            32 => {
                self.types.insert(at(0)?, Type::Pointer(at(2)?));
            }
            43 => {
                self.constants.insert(at(1)?, at(2)?);
            }
            59 => self.variables.push(Variable {
                pointer: at(0)?,
                id: at(1)?,
                class: at(2)?,
            }),
            61 => {
                self.loaded.insert(at(1)?, at(2)?);
            }
            60 => return Err("an atomic operation on a texture".into()),
            98 => {
                if let Some(image) = self.loaded.get(&at(2)?) {
                    self.reads.push(*image)
                }
            }
            71 => {
                let value = w.get(2).copied().unwrap_or(0);
                self.decorations.insert((at(0)?, None, at(1)?), value);
            }
            72 => {
                let value = w.get(3).copied().unwrap_or(0);
                let key = (at(0)?, Some(at(1)?), at(2)?);
                self.decorations.insert(key, value);
            }
            86 => {
                if let Some(sampler) = self.loaded.get(&at(3)?).copied() {
                    self.loaded.insert(at(1)?, sampler);
                }
            }
            87..=94 | 96 | 97 => {
                let plain = !matches!(op, 89 | 90 | 93 | 94 | 97);
                if let Some(sampler) = self.loaded.get(&at(2)?) {
                    self.compares[usize::from(plain)].push(*sampler)
                }
            }
            _ => {}
        }
        Ok(())
    }
}

pub fn read(code: &[u8], stage: Stages) -> Result<Interface> {
    let (parts, tail) = code.as_chunks::<4>();
    let words: Vec<u32> = parts.iter().map(|b| u32::from_le_bytes(*b)).collect();
    let ([MAGIC, version, _, _, _, body @ ..], []) = (&words[..], tail) else {
        return Err("this is no SPIR-V".into());
    };
    let mut out = Interface {
        form: Form::Spirv,
        ..Default::default()
    };
    if *version > NEWEST {
        out.requires.push(format!("SPIR-V version {version:#x}"))
    }
    let (mut m, mut entries, mut rest) = (Module::default(), vec![], body);
    while let Some(first) = rest.first() {
        let (op, length) = (first & 0xffff, (first >> 16) as usize);
        if length == 0 || length > rest.len() {
            return Err("an instruction is cut short".into());
        }
        let w = &rest[1..length];
        match op {
            // A device that lacks it has no format that needs it, and the group
            // layout names the format.
            17 if w == [EXTENDED_IMAGES] => {}
            17 if DECLARED.iter().any(|c| w == [c.0]) => {
                let known = DECLARED.iter().filter(|c| w == [c.0]);
                out.needs = known.fold(out.needs, |all, c| all | c.1)
            }
            17 if !CAPABILITIES.iter().any(|c| w == [c.0]) => {
                out.requires.push(format!("the capability {w:?}"))
            }
            10 if !EXTENSIONS.contains(&&text(w).0[..]) => {
                out.requires.push(format!("the extension {}", text(w).0))
            }
            15 if w.len() > 2 => entries.push((w[0], text(&w[2..]).0)),
            _ => m.take(op, w)?,
        }
        rest = &rest[length..]
    }
    let model = match stage {
        Stages::VERTEX => 0,
        Stages::FRAGMENT => 4,
        Stages::COMPUTE => 5,
        other => return Err(format!("{other:?} is no single stage")),
    };
    if entries != [(model, "main".to_owned())] {
        return Err(format!("the entry points are {entries:?}, not one main"));
    }
    for v in &m.variables {
        match v.class {
            storage::CONSTANT | storage::UNIFORM | storage::BUFFER | storage::PUSH => {
                out.resources.push(m.resource(v)?)
            }
            storage::INPUT | storage::OUTPUT
                if m.decorated(v.id, decoration::BUILT_IN).is_none() =>
            {
                let name = m.name(v.id);
                let place = m.decorated(v.id, decoration::LOCATION);
                let location = place.ok_or_else(|| format!("{name} has no location"))?;
                let (integer, components) = m.value(m.behind(v.pointer)?)?;
                let own = name.trim_start_matches("in.var.");
                let own = own.trim_start_matches("out.var.").to_owned();
                let (semantic, index) = numbered(&own);
                let input = (stage, v.class) == (Stages::VERTEX, storage::INPUT);
                let target = (stage, v.class) == (Stages::FRAGMENT, storage::OUTPUT);
                if (input || target) && index != location {
                    return Err(format!(
                        "{own} comes out at {location}: number them in order without a gap"
                    ));
                }
                if input {
                    out.inputs.push(Input {
                        semantic: semantic.to_owned(),
                        index,
                        integer,
                        components,
                    })
                } else if target {
                    out.targets += 1
                } else {
                    out.passed.push(Passed {
                        name: own,
                        location,
                        integer,
                        components,
                    })
                }
            }
            _ => {}
        }
    }
    if stage == Stages::COMPUTE {
        out.group_size = m.group_size.ok_or("a compute shader without a size")?
    }
    Ok(out)
}

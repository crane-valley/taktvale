use crate::Fault;
use taktvale_gpu::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PassId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Image {
    pub(crate) resource: u32,
    pub(crate) version: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Blob {
    pub(crate) resource: u32,
    pub(crate) version: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clear {
    Color([f32; 4]),
    Depth(f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextureInfo {
    pub format: Format,
    pub size: [u32; 2],
    pub samples: u32,
}

impl TextureInfo {
    pub const fn new(format: Format, size: [u32; 2]) -> Self {
        Self {
            format,
            size,
            samples: 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Raster,
    Compute,
    Copies,
    External,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Origin {
    Transient,
    Kept {
        texture: Texture,
        first: Option<Clear>,
    },
    Previous {
        pair: usize,
    },
    Next {
        pair: usize,
    },
    Surface(Surface),
    Buffer(Buffer),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Parts {
    pub mips: (u32, u32),
    pub layers: (u32, u32),
}

impl Parts {
    pub const ONE: Self = Self {
        mips: (0, 1),
        layers: (0, 1),
    };
    pub fn meets(self, other: Self) -> bool {
        let meet = |a: (u32, u32), b: (u32, u32)| a.0 < b.0 + b.1 && b.0 < a.0 + a.1;
        meet(self.mips, other.mips) && meet(self.layers, other.layers)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Way {
    Read,
    Write { keeps: bool },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Use {
    pub resource: u32,
    pub version: u32,
    pub parts: Parts,
    pub access: Access,
    pub way: Way,
    pub attachment: bool,
}

pub(crate) struct Resource {
    pub name: String,
    pub origin: Origin,
    pub shape: Shape,
    pub format: Format,
    pub size: [u32; 2],
    pub mips: u32,
    pub layers: u32,
    pub samples: u32,
    pub handed: TextureUse,
    pub versions: Vec<Version>,
}

#[derive(Default)]
pub(crate) struct Version {
    pub writer: Option<PassId>,
    pub successor: Option<PassId>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct ColorUse {
    pub resource: u32,
    pub load: Load<[f32; 4]>,
    pub into: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct DepthUse {
    pub resource: u32,
    pub layer: u32,
    pub load: Load<f32>,
    pub read_only: bool,
}

pub(crate) struct Pass {
    pub name: String,
    pub section: usize,
    pub kind: Kind,
    pub optional: bool,
    pub uses: Vec<Use>,
    pub colors: Vec<ColorUse>,
    pub depth: Option<DepthUse>,
    pub inputs: Vec<Option<u32>>,
}

#[derive(Default)]
pub struct Graph {
    pub(crate) passes: Vec<Pass>,
    pub(crate) resources: Vec<Resource>,
    pub(crate) sections: Vec<String>,
    pub(crate) pairs: Vec<TextureInfo>,
    pub(crate) fault: Option<Fault>,
}

impl Graph {
    pub fn new() -> Self {
        Self::default()
    }
    fn fail(&mut self, fault: Fault) {
        self.fault.get_or_insert(fault);
    }
    fn resource(&mut self, origin: Origin, desc: &TextureDesc) -> u32 {
        self.resources.push(Resource {
            name: desc.name.to_owned(),
            origin,
            shape: desc.shape,
            format: desc.format,
            size: desc.size,
            mips: desc.mips,
            layers: desc.layers,
            samples: desc.samples,
            handed: TextureUse::NONE,
            versions: vec![Version::default()],
        });
        self.resources.len() as u32 - 1
    }
    fn single(&mut self, name: &str, origin: Origin, info: TextureInfo) -> Image {
        let desc = TextureDesc::flat(name, info.format, info.size, TextureUse::NONE);
        Image {
            resource: self.resource(
                origin,
                &TextureDesc {
                    samples: info.samples,
                    ..desc
                },
            ),
            version: 0,
        }
    }

    pub fn transient(&mut self, name: &str, info: TextureInfo) -> Image {
        self.single(name, Origin::Transient, info)
    }
    /// Belongs to the caller and keeps its content. `first` fills the parts
    /// that are read before anything was drawn into them.
    pub fn kept(&mut self, texture: Texture, desc: &TextureDesc, first: Option<Clear>) -> Image {
        Image {
            resource: self.resource(Origin::Kept { texture, first }, desc),
            version: 0,
        }
    }
    pub fn buffer(&mut self, name: &str, buffer: Buffer) -> Blob {
        let Image { resource, version } = self.single(
            name,
            Origin::Buffer(buffer),
            TextureInfo::new(Format::R8Uint, [1, 1]),
        );
        Blob { resource, version }
    }
    pub fn history(&mut self, name: &str, info: TextureInfo) -> (Image, Image) {
        let pair = self.pairs.len();
        self.pairs.push(info);
        let before = self.single(&format!("{name} before"), Origin::Previous { pair }, info);
        (
            before,
            self.single(&format!("{name} now"), Origin::Next { pair }, info),
        )
    }
    pub fn surface(&mut self, name: &str, surface: Surface, info: SurfaceInfo) -> Image {
        let info = TextureInfo::new(info.format, info.size);
        self.single(name, Origin::Surface(surface), info)
    }

    fn pass(&mut self, section: &str, name: &str, kind: Kind) -> PassId {
        let section = self
            .sections
            .iter()
            .position(|s| s == section)
            .unwrap_or_else(|| {
                self.sections.push(section.to_owned());
                self.sections.len() - 1
            });
        self.passes.push(Pass {
            name: name.to_owned(),
            section,
            kind,
            optional: false,
            uses: vec![],
            colors: vec![],
            depth: None,
            inputs: vec![],
        });
        PassId(self.passes.len() as u32 - 1)
    }
    /// Passes run in the order of declaration wherever their uses allow it.
    /// Times are reported by section. Passes that run as one have one time, which
    /// belongs to the section of the first.
    pub fn raster(&mut self, section: &str, name: &str) -> PassId {
        self.pass(section, name, Kind::Raster)
    }
    pub fn compute(&mut self, section: &str, name: &str) -> PassId {
        self.pass(section, name, Kind::Compute)
    }
    pub fn copies(&mut self, section: &str, name: &str) -> PassId {
        self.pass(section, name, Kind::Copies)
    }
    /// A pass whose calls the contract does not see. It never has the surface.
    pub fn external(&mut self, section: &str, name: &str) -> PassId {
        self.pass(section, name, Kind::External)
    }
    /// A frame may leave this pass out. Its results then stay as they were.
    pub fn optional(&mut self, pass: PassId) {
        self.passes[pass.0 as usize].optional = true
    }

    fn check(&mut self, pass: PassId, resource: u32, parts: Parts, kinds: &[Kind]) -> bool {
        let r = &self.resources[resource as usize];
        let p = &self.passes[pass.0 as usize];
        let fits = parts.mips.1 > 0
            && parts.layers.1 > 0
            && parts.mips.0 + parts.mips.1 <= r.mips
            && parts.layers.0 + parts.layers.1 <= r.layers;
        if !fits {
            let why = format!(
                "{}: {} has {} mips and {} layers",
                p.name, r.name, r.mips, r.layers
            );
            self.fail(Fault::Misuse(why));
            return false;
        }
        let shown = matches!(r.origin, Origin::Surface(_));
        if !kinds.contains(&p.kind) || p.kind == Kind::External && shown {
            let why = format!(
                "{}: a pass of kind {:?} does not use {} like that",
                p.name, p.kind, r.name
            );
            self.fail(Fault::Misuse(why));
            return false;
        }
        true
    }
    fn read(
        &mut self,
        pass: PassId,
        resource: u32,
        version: u32,
        parts: Parts,
        access: Access,
        attachment: bool,
    ) {
        self.passes[pass.0 as usize].uses.push(Use {
            resource,
            version,
            parts,
            access,
            way: Way::Read,
            attachment,
        })
    }
    fn write(
        &mut self,
        pass: PassId,
        resource: u32,
        version: u32,
        parts: Parts,
        access: Access,
        keeps: bool,
    ) -> u32 {
        let way = Way::Write { keeps };
        let attachment = matches!(
            access,
            Access::COLOR | Access::RESOLVE | Access::DEPTH_WRITE
        );
        self.passes[pass.0 as usize].uses.push(Use {
            resource,
            version,
            parts,
            access,
            way,
            attachment,
        });
        let versions = &mut self.resources[resource as usize].versions;
        let rival = versions[version as usize].successor.replace(pass);
        versions.push(Version {
            writer: Some(pass),
            successor: None,
        });
        let next = versions.len() as u32 - 1;
        if let Some(rival) = rival {
            let name = |p: PassId| self.passes[p.0 as usize].name.clone();
            let resource = self.resources[resource as usize].name.clone();
            self.fail(Fault::WriteConflict {
                resource,
                passes: [name(rival), name(pass)],
            })
        }
        next
    }

    pub fn color(&mut self, pass: PassId, image: Image, load: Load<[f32; 4]>) -> Image {
        self.draw(pass, image, load, None)
    }
    /// Draws with several samples per pixel and leaves their average in `into`
    /// at the end of the pass. The samples themselves are stored only if a
    /// later pass draws on.
    pub fn color_resolved(
        &mut self,
        pass: PassId,
        image: Image,
        load: Load<[f32; 4]>,
        into: Image,
    ) -> (Image, Image) {
        if !self.check(pass, into.resource, Parts::ONE, &[Kind::Raster]) {
            return (image, into);
        }
        let image = self.draw(pass, image, load, Some(into.resource));
        let version = self.write(
            pass,
            into.resource,
            into.version,
            Parts::ONE,
            Access::RESOLVE,
            false,
        );
        (image, Image { version, ..into })
    }
    fn draw(
        &mut self,
        pass: PassId,
        image: Image,
        load: Load<[f32; 4]>,
        into: Option<u32>,
    ) -> Image {
        if !self.check(pass, image.resource, Parts::ONE, &[Kind::Raster]) {
            return image;
        }
        self.passes[pass.0 as usize].colors.push(ColorUse {
            resource: image.resource,
            load,
            into,
        });
        let keeps = load == Load::Keep;
        let version = self.write(
            pass,
            image.resource,
            image.version,
            Parts::ONE,
            Access::COLOR,
            keeps,
        );
        Image { version, ..image }
    }
    pub fn depth(&mut self, pass: PassId, image: Image, layer: u32, load: Load<f32>) -> Image {
        let parts = Parts {
            mips: (0, 1),
            layers: (layer, 1),
        };
        if !self.check(pass, image.resource, parts, &[Kind::Raster]) {
            return image;
        }
        self.passes[pass.0 as usize].depth = Some(DepthUse {
            resource: image.resource,
            layer,
            load,
            read_only: false,
        });
        let keeps = load == Load::Keep;
        let version = self.write(
            pass,
            image.resource,
            image.version,
            parts,
            Access::DEPTH_WRITE,
            keeps,
        );
        Image { version, ..image }
    }
    pub fn depth_test(&mut self, pass: PassId, image: Image, layer: u32) {
        let parts = Parts {
            mips: (0, 1),
            layers: (layer, 1),
        };
        if self.check(pass, image.resource, parts, &[Kind::Raster]) {
            self.passes[pass.0 as usize].depth = Some(DepthUse {
                resource: image.resource,
                layer,
                load: Load::Keep,
                read_only: true,
            });
            self.read(
                pass,
                image.resource,
                image.version,
                parts,
                Access::DEPTH_READ,
                true,
            )
        }
    }
    pub fn sample(&mut self, pass: PassId, image: Image, stages: Stages) {
        let mips = self.whole(image).mips;
        self.sample_mips(pass, image, stages, mips)
    }
    pub fn sample_mips(&mut self, pass: PassId, image: Image, stages: Stages, mips: (u32, u32)) {
        let parts = Parts {
            mips,
            ..self.whole(image)
        };
        let own = self.passes[pass.0 as usize].kind;
        let kind = match stages {
            _ if own == Kind::External => own,
            Stages::COMPUTE => Kind::Compute,
            _ => Kind::Raster,
        };
        if stages.contains(Stages::COMPUTE) && kind == Kind::Raster || stages.is_empty() {
            return self.fail(Fault::Misuse(format!(
                "{stages:?} are not the stages of one pass"
            )));
        }
        if self.check(pass, image.resource, parts, &[kind]) {
            self.read(
                pass,
                image.resource,
                image.version,
                parts,
                Access::sampled(stages),
                false,
            )
        }
    }
    /// What a pass writes with `Binding::TextureWrite`. Texels that it leaves
    /// alone are lost unless it `keeps` them, and so is what the same binding
    /// would read.
    pub fn write_texture(
        &mut self,
        pass: PassId,
        image: Image,
        mip: u32,
        layers: (u32, u32),
        keeps: bool,
    ) -> Image {
        let parts = Parts {
            mips: (mip, 1),
            layers,
        };
        let (resource, access) = (image.resource, Access::STORAGE_WRITE);
        if !self.check(pass, resource, parts, &[Kind::Compute, Kind::External]) {
            return image;
        }
        let version = self.write(pass, resource, image.version, parts, access, keeps);
        Image { version, ..image }
    }
    /// `input` is the number in `Binding::PixelInput`. Passes that share their
    /// attachments share these numbers.
    pub fn pixel(&mut self, pass: PassId, image: Image, input: u8) {
        if !self.check(pass, image.resource, Parts::ONE, &[Kind::Raster]) {
            return;
        }
        let inputs = &mut self.passes[pass.0 as usize].inputs;
        if inputs.len() <= input as usize {
            inputs.resize(input as usize + 1, None)
        }
        if inputs[input as usize].replace(image.resource).is_some() {
            let why = format!(
                "{}: input {input} is used twice",
                self.passes[pass.0 as usize].name
            );
            self.fail(Fault::Misuse(why))
        }
        self.read(
            pass,
            image.resource,
            image.version,
            Parts::ONE,
            Access::PIXEL_INPUT,
            false,
        )
    }
    pub fn read_buffer(&mut self, pass: PassId, blob: Blob, access: Access) {
        let kind = self.passes[pass.0 as usize].kind;
        if self.check(pass, blob.resource, Parts::ONE, &[kind]) {
            let known = match kind {
                Kind::External => {
                    Access::storage(Stages::GRAPHICS)
                        | Access::STORAGE_COMPUTE
                        | Access::CONSTANT
                        | Access::VERTEX
                        | Access::INDEX
                        | Access::INDIRECT
                }
                Kind::Raster => {
                    Access::storage(Stages::GRAPHICS)
                        | Access::CONSTANT
                        | Access::VERTEX
                        | Access::INDEX
                        | Access::INDIRECT
                }
                Kind::Compute => Access::STORAGE_COMPUTE | Access::CONSTANT | Access::INDIRECT,
                Kind::Copies => Access::COPY_SOURCE,
            };
            if access.is_empty() || !known.contains(access) {
                self.fail(Fault::Misuse(format!(
                    "a pass of kind {kind:?} does not read a buffer as {access:?}"
                )))
            }
            self.read(pass, blob.resource, blob.version, Parts::ONE, access, false)
        }
    }
    pub fn write_buffer(&mut self, pass: PassId, blob: Blob) -> Blob {
        self.write_blob(pass, blob, Access::COPY_TARGET, &[Kind::Copies])
    }
    pub fn write_storage(&mut self, pass: PassId, blob: Blob) -> Blob {
        let kinds = [Kind::Compute, Kind::External];
        self.write_blob(pass, blob, Access::STORAGE_WRITE, &kinds)
    }
    /// The calls of the pass do with the buffer what they like. They find it in
    /// `Access::EXTERNAL` and leave it there.
    pub fn hand_over_buffer(&mut self, pass: PassId, blob: Blob) -> Blob {
        self.write_blob(pass, blob, Access::EXTERNAL, &[Kind::External])
    }
    /// The same for every part of an image. `uses` is what these calls need it
    /// made for, if the plan makes it.
    pub fn hand_over(
        &mut self,
        pass: PassId,
        image: Image,
        uses: TextureUse,
        keeps: bool,
    ) -> Image {
        let (parts, resource) = (self.whole(image), image.resource);
        if !self.check(pass, resource, parts, &[Kind::External]) {
            return image;
        }
        self.resources[resource as usize].handed |= uses;
        let access = Access::EXTERNAL;
        let version = self.write(pass, resource, image.version, parts, access, keeps);
        Image { version, ..image }
    }
    fn write_blob(&mut self, pass: PassId, blob: Blob, access: Access, kinds: &[Kind]) -> Blob {
        if !self.check(pass, blob.resource, Parts::ONE, kinds) {
            return blob;
        }
        let version = self.write(pass, blob.resource, blob.version, Parts::ONE, access, true);
        Blob { version, ..blob }
    }
    fn whole(&self, image: Image) -> Parts {
        let r = &self.resources[image.resource as usize];
        Parts {
            mips: (0, r.mips),
            layers: (0, r.layers),
        }
    }
    pub fn copy_from(&mut self, pass: PassId, image: Image) {
        let parts = self.whole(image);
        if self.check(pass, image.resource, parts, &[Kind::Copies]) {
            self.read(
                pass,
                image.resource,
                image.version,
                parts,
                Access::COPY_SOURCE,
                false,
            )
        }
    }
    /// For copies that fill the whole image.
    pub fn copy_into(&mut self, pass: PassId, image: Image) -> Image {
        self.copy(pass, image, false)
    }
    /// For copies that leave a part of the image as it was.
    pub fn copy_part_into(&mut self, pass: PassId, image: Image) -> Image {
        self.copy(pass, image, true)
    }
    fn copy(&mut self, pass: PassId, image: Image, keeps: bool) -> Image {
        let parts = self.whole(image);
        if !self.check(pass, image.resource, parts, &[Kind::Copies]) {
            return image;
        }
        let version = self.write(
            pass,
            image.resource,
            image.version,
            parts,
            Access::COPY_TARGET,
            keeps,
        );
        Image { version, ..image }
    }
}

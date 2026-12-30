use crate::*;
use std::ops::Range;

pub trait Device: Sized {
    type Recording<'a>: Recording
    where
        Self: 'a;
    type Loader: Loader<Loaded = Self::Loaded>;
    type Loaded: Send;

    fn id(&self) -> DeviceId;
    fn support(&self) -> &Support;

    fn create_buffer(&mut self, desc: &BufferDesc) -> Result<Buffer>;
    fn create_texture(&mut self, desc: &TextureDesc) -> Result<Texture>;
    fn create_transients(&mut self, descs: &[TransientDesc]) -> Result<Vec<Transient>>;
    fn create_target(&mut self, desc: &TargetDesc) -> Result<Target>;
    fn create_group_layout(&mut self, desc: &GroupLayoutDesc) -> Result<GroupLayout>;
    fn create_group(&mut self, desc: &GroupDesc) -> Result<Group>;
    fn create_signature(&mut self, desc: &SignatureDesc) -> Result<Signature>;
    fn create_pipelines(&mut self, descs: &[PipelineDesc]) -> Result<Vec<Pipeline>>;
    fn create_compute_pipelines(
        &mut self,
        descs: &[ComputePipelineDesc],
    ) -> Result<Vec<ComputePipeline>>;

    fn destroy_buffer(&mut self, buffer: Buffer) -> Result<()>;
    fn destroy_texture(&mut self, texture: Texture) -> Result<()>;
    fn destroy_target(&mut self, target: Target) -> Result<()>;
    fn destroy_group(&mut self, group: Group) -> Result<()>;

    fn loader(&self) -> Result<Self::Loader>;
    fn ready(&self, loaded: &Self::Loaded) -> Result<bool>;
    fn adopt(&mut self, loaded: Self::Loaded) -> Result<Adopted>;

    fn seal(&mut self);
    fn created(&self) -> Created;

    fn surface(&self, surface: Surface) -> Result<SurfaceInfo>;
    fn resize_surface(&mut self, surface: Surface, size: [u32; 2]) -> Result<()>;
    fn destroy_surface(&mut self, surface: Surface) -> Result<()>;

    fn record(&mut self) -> Result<Self::Recording<'_>>;
    fn wait(&mut self, submission: Submission) -> Result<()>;
    fn done(&mut self) -> Result<Submission>;
    fn wait_idle(&mut self) -> Result<()>;

    fn read(&mut self, readback: Readback) -> Result<Option<Vec<u8>>>;
    fn timings(&mut self) -> Result<Option<Timings>>;
}

pub trait Loader: Send {
    type Loaded;

    fn create_buffer(&mut self, desc: &BufferDesc, after: Access) -> Result<NewBuffer>;
    fn create_texture(&mut self, desc: &TextureDesc, after: Access) -> Result<NewTexture>;
    fn write_buffer(&mut self, to: NewBuffer, offset: u64, bytes: &[u8]) -> Result<()>;
    fn write_texture(
        &mut self,
        to: NewPart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()>;
    fn finish(&mut self) -> Result<Self::Loaded>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NewBuffer(pub usize);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NewTexture(pub usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NewPart {
    pub texture: NewTexture,
    pub mip: u32,
    pub layer: u32,
    pub origin: [u32; 2],
}

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Adopted {
    pub buffers: Vec<Buffer>,
    pub textures: Vec<Texture>,
}

pub trait Recording: Sized {
    type Commands<'r>: Commands<Finished = Self::Finished> + Send
    where
        Self: 'r;
    type Finished: Send;

    fn commands(&self) -> Result<Self::Commands<'_>>;
    fn submit(self, finished: impl IntoIterator<Item = Self::Finished>) -> Result<Submission>;
}

pub type CommandsOf<'a, 'r, D> = <<D as Device>::Recording<'a> as Recording>::Commands<'r>;

pub trait Native<D: Device> {
    fn record<'a: 'r, 'r>(&mut self, commands: &mut CommandsOf<'a, 'r, D>)
    where
        D: 'a,
        D::Recording<'a>: 'r;
}

pub trait Commands: Sized {
    type Finished;
    type Copies: Copies<Commands = Self> + Send;
    type Raster: Raster<Commands = Self> + Send;
    type Compute: Compute<Commands = Self> + Send;

    fn barriers(&mut self, barriers: &[Barrier]);
    fn copies(self, name: &str, timer: Option<u16>) -> Self::Copies;
    fn raster(self, desc: &PassDesc) -> Self::Raster;
    fn compute(self, name: &str, timer: Option<u16>) -> Self::Compute;
    fn acquire(&mut self, surface: Surface) -> Result<Acquired>;
    fn finish(self) -> Self::Finished;
}

pub trait Copies {
    type Commands;

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, bytes: &[u8]);
    fn write_texture(&mut self, to: TexturePart, size: [u32; 2], row_bytes: u32, bytes: &[u8]);
    fn copy_texture(&mut self, from: TexturePart, to: TexturePart, size: [u32; 2]);
    fn unpack_texture(&mut self, from: BufferImage, to: TexturePart, size: [u32; 2]);
    fn read_texture(&mut self, from: TexturePart, size: [u32; 2]) -> Result<Readback>;
    fn read_buffer(&mut self, from: Buffer, offset: u64, size: u64) -> Result<Readback>;
    fn end(self) -> Self::Commands;
}

pub trait Raster {
    type Commands;

    fn pipeline(&mut self, pipeline: Pipeline);
    fn group(&mut self, index: usize, group: Group);
    fn data(&mut self, bytes: &[u8]);
    fn vertices(&mut self, stream: usize, buffer: Buffer, offset: u64);
    fn indices(&mut self, buffer: Buffer, offset: u64, format: IndexFormat);
    fn viewport(&mut self, area: Rect);
    fn scissor(&mut self, area: Rect);
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>);
    fn draw_indexed(&mut self, indices: Range<u32>, base: i32, instances: Range<u32>);
    fn draw_indirect(&mut self, args: Buffer, offset: u64, count: u32);
    fn draw_indexed_indirect(&mut self, args: Buffer, offset: u64, count: u32);
    fn end(self) -> Self::Commands;
}

pub trait Compute {
    type Commands;

    fn pipeline(&mut self, pipeline: ComputePipeline);
    fn group(&mut self, index: usize, group: Group);
    fn data(&mut self, bytes: &[u8]);
    fn dispatch(&mut self, groups: [u32; 3]);
    fn dispatch_indirect(&mut self, args: Buffer, offset: u64);
    fn end(self) -> Self::Commands;
}

pub fn late_pipeline(name: &str, created: &mut Created) -> Result<()> {
    if cfg!(debug_assertions) {
        return Err(Error::Sealed(name.to_owned()));
    }
    created.late_pipelines += 1;
    Ok(())
}

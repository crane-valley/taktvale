use crate::*;
use std::ops::Range;

/// Objects come and go only between two recordings. What runs beside the
/// device on other threads: the `Commands` of an open recording, `Loader`s.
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
    /// Textures whose content lives inside one frame. The backend decides who
    /// shares memory and tells the caller.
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

    /// A destroyed object stays alive until the last submission that used it
    /// is done. Its handle is stale at once.
    fn destroy_buffer(&mut self, buffer: Buffer) -> Result<()>;
    fn destroy_texture(&mut self, texture: Texture) -> Result<()>;
    fn destroy_target(&mut self, target: Target) -> Result<()>;
    fn destroy_group(&mut self, group: Group) -> Result<()>;

    fn loader(&self) -> Result<Self::Loader>;
    /// Whether the copies are done, so that the next submission will not wait
    /// for them on the GPU.
    fn ready(&self, loaded: &Self::Loaded) -> Result<bool>;
    /// Gives handles to what a loader made. Never waits on the CPU.
    fn adopt(&mut self, loaded: Self::Loaded) -> Result<Adopted>;

    /// Ends loading. A pipeline created afterwards is an error in a debug build
    /// and counted in a release build.
    fn seal(&mut self);
    fn created(&self) -> Created;

    fn surface(&self, surface: Surface) -> Result<SurfaceInfo>;
    /// `size` is a wish, as the viewer sees it, and `surface` tells what came of
    /// it. `[0, 0]` hides the surface: `acquire` says `Skip` and the targets stay
    /// valid. Does nothing if the images still fit.
    fn resize_surface(&mut self, surface: Surface, size: [u32; 2]) -> Result<()>;
    /// When it returns, neither the GPU nor the display uses the window.
    fn destroy_surface(&mut self, surface: Surface) -> Result<()>;

    /// Waits until a frame slot is free. A recording that is dropped instead of
    /// submitted never happened.
    fn record(&mut self) -> Result<Self::Recording<'_>>;
    fn wait(&mut self, submission: Submission) -> Result<()>;
    fn done(&mut self) -> Result<Submission>;
    fn wait_idle(&mut self) -> Result<()>;

    /// The captured bytes, texels in tightly packed rows, once they arrived.
    fn read(&mut self, readback: Readback) -> Result<Option<Vec<u8>>>;
    fn timings(&mut self) -> Result<Option<Timings>>;
}

/// Waits for staging memory when it has to, so it has no upload limit. What a
/// dropped loader or a dropped batch made is destroyed.
pub trait Loader: Send {
    type Loaded;

    /// `after` is the access the resource has when the device adopts it.
    fn create_buffer(&mut self, desc: &BufferDesc, after: Access) -> Result<NewBuffer>;
    fn create_texture(&mut self, desc: &TextureDesc, after: Access) -> Result<NewTexture>;
    fn write_buffer(&mut self, to: NewBuffer, offset: u64, bytes: &[u8]) -> Result<()>;
    /// `row_bytes` is the distance between rows of blocks in `bytes`.
    fn write_texture(
        &mut self,
        to: NewPart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()>;
    /// Closes the batch. A mip is written whole or not at all. One that was not
    /// is undefined, and its first barrier comes from `Access::NONE`.
    fn finish(&mut self) -> Result<Self::Loaded>;
}

/// The place in the batch of a loader. Not a handle: nothing but the loader
/// takes it.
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

/// Handles in the order in which the loader created the resources.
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
    /// Runs the commands in the order given here, whichever was finished first,
    /// and presents every surface that was acquired. Returns the first mistake.
    fn submit(self, finished: impl IntoIterator<Item = Self::Finished>) -> Result<Submission>;
}

pub type CommandsOf<'a, 'r, D> = <<D as Device>::Recording<'a> as Recording>::Commands<'r>;

/// Calls outside of the contract, written for one backend and handed to code
/// that is written for any.
pub trait Native<D: Device> {
    fn record<'a: 'r, 'r>(&mut self, commands: &mut CommandsOf<'a, 'r, D>)
    where
        D: 'a,
        D::Recording<'a>: 'r;
}

/// Calls that return nothing keep their first mistake until `submit`.
pub trait Commands: Sized {
    type Finished;
    type Copies: Copies<Commands = Self> + Send;
    type Raster: Raster<Commands = Self> + Send;
    type Compute: Compute<Commands = Self> + Send;

    fn barriers(&mut self, barriers: &[Barrier]);
    fn copies(self, name: &str, timer: Option<u16>) -> Self::Copies;
    fn raster(self, desc: &PassDesc) -> Self::Raster;
    fn compute(self, name: &str, timer: Option<u16>) -> Self::Compute;
    /// Once per submission. Call it as late as possible, right before the first
    /// pass that writes to the surface is recorded, and in the same commands. A
    /// recording that is dropped leaves the image to the next one that acquires.
    fn acquire(&mut self, surface: Surface) -> Result<Acquired>;
    fn finish(self) -> Self::Finished;
}

/// The writes of one pass have no order, so no two of them reach the same
/// bytes or texels.
pub trait Copies {
    type Commands;

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, bytes: &[u8]);
    /// `row_bytes` is the distance between rows of blocks in `bytes`.
    fn write_texture(&mut self, to: TexturePart, size: [u32; 2], row_bytes: u32, bytes: &[u8]);
    fn copy_texture(&mut self, from: TexturePart, to: TexturePart, size: [u32; 2]);
    /// How a compute pass fills a texture of any format, compressed and sRGB
    /// ones too, which no API writes from a shader.
    fn unpack_texture(&mut self, from: BufferImage, to: TexturePart, size: [u32; 2]);
    fn read_texture(&mut self, from: TexturePart, size: [u32; 2]) -> Result<Readback>;
    fn read_buffer(&mut self, from: Buffer, offset: u64, size: u64) -> Result<Readback>;
    fn end(self) -> Self::Commands;
}

pub trait Raster {
    type Commands;

    /// Comes before the groups and the data, which belong to its signature.
    fn pipeline(&mut self, pipeline: Pipeline);
    fn group(&mut self, index: usize, group: Group);
    fn data(&mut self, bytes: &[u8]);
    fn vertices(&mut self, stream: usize, buffer: Buffer, offset: u64);
    fn indices(&mut self, buffer: Buffer, offset: u64, format: IndexFormat);
    /// Starts as the whole target in every pass.
    fn viewport(&mut self, area: Rect);
    /// Starts as the area of the pass and never leaves it.
    fn scissor(&mut self, area: Rect);
    /// The instance number of a shader starts at 0 in every draw. The vertex
    /// number does not on every API, so a pipeline without a vertex stream
    /// draws vertices from 0.
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>);
    fn draw_indexed(&mut self, indices: Range<u32>, base: i32, instances: Range<u32>);
    /// `count` packed `DrawArgs`. The streams and the index buffer are those
    /// bound here for all of them.
    fn draw_indirect(&mut self, args: Buffer, offset: u64, count: u32);
    fn draw_indexed_indirect(&mut self, args: Buffer, offset: u64, count: u32);
    fn end(self) -> Self::Commands;
}

/// The dispatches of one pass may run at the same time. One that needs what
/// another wrote belongs into the next pass.
pub trait Compute {
    type Commands;

    fn pipeline(&mut self, pipeline: ComputePipeline);
    fn group(&mut self, index: usize, group: Group);
    fn data(&mut self, bytes: &[u8]);
    fn dispatch(&mut self, groups: [u32; 3]);
    /// Three words: the groups along each axis.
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

use crate::{NullDevice, check::Checker};
use std::{ops::Range, sync::Mutex};
use taktvale_gpu::*;

/// A call as a recorder saw it. Nothing is checked before the submission puts
/// all recorders in order.
#[derive(Clone, Debug)]
pub(crate) enum Op {
    Barriers(Vec<Barrier>),
    Acquire(Surface),
    Copies {
        name: String,
        timer: Option<u16>,
    },
    Compute {
        name: String,
        timer: Option<u16>,
    },
    Raster(RasterPass),
    Native {
        name: String,
        timer: Option<u16>,
    },
    NativeDraws,
    WriteBuffer {
        buffer: Buffer,
        offset: u64,
        len: u64,
        words: Option<Vec<u8>>,
        kept: Option<Vec<u8>>,
    },
    WriteTexture {
        to: TexturePart,
        size: [u32; 2],
        row_bytes: u32,
        len: usize,
        kept: Option<Vec<u8>>,
    },
    CopyTexture {
        from: TexturePart,
        to: TexturePart,
        size: [u32; 2],
    },
    UnpackTexture {
        from: BufferImage,
        to: TexturePart,
        size: [u32; 2],
    },
    ReadTexture {
        from: TexturePart,
        size: [u32; 2],
    },
    ReadBuffer {
        from: Buffer,
        offset: u64,
        size: u64,
    },
    Pipeline(Pipeline),
    ComputePipeline(ComputePipeline),
    Group(usize, Group),
    Data(usize, Option<Vec<u8>>),
    Vertices(usize, Buffer, u64),
    Indices(Buffer, u64, IndexFormat),
    Viewport(Rect),
    Scissor(Rect),
    Draw {
        vertices: Range<u32>,
        instances: Range<u32>,
    },
    DrawIndexed {
        indices: Range<u32>,
        instances: Range<u32>,
    },
    DrawIndirect {
        args: Buffer,
        offset: u64,
        count: u32,
        indexed: bool,
    },
    Dispatch([u32; 3]),
    DispatchIndirect {
        args: Buffer,
        offset: u64,
    },
    End,
}

#[derive(Clone, Debug)]
pub(crate) struct RasterPass {
    pub name: String,
    pub target: Target,
    pub colors: Vec<ColorOps>,
    pub depth: Option<DepthOps>,
    pub area: Option<Rect>,
    pub timer: Option<u16>,
}

pub struct NullRecording<'a> {
    device: &'a mut NullDevice,
    serial: u64,
    open: Mutex<Open>,
}

#[derive(Default)]
struct Open {
    acquired: Vec<Surface>,
    readbacks: Vec<Readback>,
}

pub struct NullCommands<'r> {
    recording: &'r NullRecording<'r>,
    ops: Vec<Op>,
}
impl NullCommands<'_> {
    /// Stands for calls outside of the contract. Whatever is in
    /// `Access::EXTERNAL` counts as written by them.
    pub fn native(&mut self, name: &str, timer: Option<u16>) {
        let name = name.to_owned();
        self.ops.push(Op::Native { name, timer })
    }
    fn kept(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        self.recording.device.keep_bytes.then(|| bytes.to_vec())
    }
}
pub struct NullCopies<'r>(NullCommands<'r>);
pub struct NullRaster<'r>(NullCommands<'r>);
pub struct NullCompute<'r>(NullCommands<'r>);

impl NullRaster<'_> {
    /// Stands for draws outside of the contract. What was bound is gone.
    pub fn native(&mut self) {
        self.0.ops.push(Op::NativeDraws)
    }
}

pub struct NullFinished {
    serial: u64,
    ops: Vec<Op>,
}

impl<'a> NullRecording<'a> {
    pub(crate) fn new(device: &'a mut NullDevice) -> Self {
        device.recordings += 1;
        let serial = device.recordings;
        Self {
            device,
            serial,
            open: Mutex::default(),
        }
    }
    fn open(&self) -> std::sync::MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for NullRecording<'_> {
    fn drop(&mut self) {
        let dropped = std::mem::take(&mut self.open().readbacks);
        let mut pool = self
            .device
            .readbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for readback in dropped {
            let _ = pool.remove(readback);
        }
    }
}

impl<'a> Recording for NullRecording<'a> {
    type Commands<'r>
        = NullCommands<'r>
    where
        Self: 'r;
    type Finished = NullFinished;

    fn commands(&self) -> Result<NullCommands<'_>> {
        self.device.alive()?;
        Ok(NullCommands {
            recording: self,
            ops: vec![],
        })
    }
    fn submit(self, finished: impl IntoIterator<Item = NullFinished>) -> Result<Submission> {
        self.device.alive()?;
        let readbacks = std::mem::take(&mut self.open().readbacks);
        let serial = self.serial;
        let mut checker = Checker::new(self.device);
        let run = || {
            for part in finished {
                if part.serial != serial {
                    return Err(Error::Stale("commands of another recording".into()));
                }
                for op in part.ops {
                    checker.run(op)?
                }
            }
            checker.submit()
        };
        let done = run();
        drop(checker);
        if done.is_err() {
            self.open().readbacks = readbacks
        }
        done
    }
}

impl<'r> Commands for NullCommands<'r> {
    type Finished = NullFinished;
    type Copies = NullCopies<'r>;
    type Raster = NullRaster<'r>;
    type Compute = NullCompute<'r>;

    fn barriers(&mut self, barriers: &[Barrier]) {
        self.ops.push(Op::Barriers(barriers.to_vec()))
    }
    fn copies(mut self, name: &str, timer: Option<u16>) -> NullCopies<'r> {
        self.ops.push(Op::Copies {
            name: name.to_owned(),
            timer,
        });
        NullCopies(self)
    }
    fn raster(mut self, desc: &PassDesc) -> NullRaster<'r> {
        self.ops.push(Op::Raster(RasterPass {
            name: desc.name.to_owned(),
            target: desc.target,
            colors: desc.colors.to_vec(),
            depth: desc.depth,
            area: desc.area,
            timer: desc.timer,
        }));
        NullRaster(self)
    }
    fn compute(mut self, name: &str, timer: Option<u16>) -> NullCompute<'r> {
        self.ops.push(Op::Compute {
            name: name.to_owned(),
            timer,
        });
        NullCompute(self)
    }
    fn acquire(&mut self, surface: Surface) -> Result<Acquired> {
        self.recording.device.alive()?;
        let known = self.recording.device.surfaces.get(surface)?;
        let answer = if known.hidden {
            Acquired::Skip
        } else {
            known.state
        };
        if answer == Acquired::Ready {
            let mut open = self.recording.open();
            if open.acquired.contains(&surface) {
                return Err(Error::invalid(
                    "a surface hands out one image per submission",
                ));
            }
            open.acquired.push(surface);
            drop(open);
            self.ops.push(Op::Acquire(surface))
        }
        Ok(answer)
    }
    fn finish(self) -> NullFinished {
        NullFinished {
            serial: self.recording.serial,
            ops: self.ops,
        }
    }
}

impl NullCopies<'_> {
    fn readback(&self, bytes: u64) -> Readback {
        let device = &self.0.recording.device;
        let next = Submission(device.submitted.0 + 1);
        let readback = device
            .readbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((next, bytes as usize));
        self.0.recording.open().readbacks.push(readback);
        readback
    }
}

impl<'r> Copies for NullCopies<'r> {
    type Commands = NullCommands<'r>;

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, bytes: &[u8]) {
        let object = self.0.recording.device.buffers.get(buffer);
        let words = object
            .is_ok_and(|b| b.uses.contains(BufferUse::INDIRECT))
            .then(|| bytes.to_vec());
        self.0.ops.push(Op::WriteBuffer {
            buffer,
            offset,
            len: bytes.len() as u64,
            words,
            kept: self.0.kept(bytes),
        })
    }
    fn write_texture(&mut self, to: TexturePart, size: [u32; 2], row_bytes: u32, bytes: &[u8]) {
        self.0.ops.push(Op::WriteTexture {
            to,
            size,
            row_bytes,
            len: bytes.len(),
            kept: self.0.kept(bytes),
        })
    }
    fn copy_texture(&mut self, from: TexturePart, to: TexturePart, size: [u32; 2]) {
        self.0.ops.push(Op::CopyTexture { from, to, size })
    }
    fn unpack_texture(&mut self, from: BufferImage, to: TexturePart, size: [u32; 2]) {
        self.0.ops.push(Op::UnpackTexture { from, to, size })
    }
    fn read_texture(&mut self, from: TexturePart, size: [u32; 2]) -> Result<Readback> {
        let format = self.0.recording.device.textures.get(from.texture)?.format;
        self.0.ops.push(Op::ReadTexture { from, size });
        Ok(self.readback(format.bytes(size)))
    }
    fn read_buffer(&mut self, from: Buffer, offset: u64, size: u64) -> Result<Readback> {
        self.0.recording.device.buffers.get(from)?;
        self.0.ops.push(Op::ReadBuffer { from, offset, size });
        Ok(self.readback(size))
    }
    fn end(mut self) -> NullCommands<'r> {
        self.0.ops.push(Op::End);
        self.0
    }
}

impl<'r> Raster for NullRaster<'r> {
    type Commands = NullCommands<'r>;

    fn pipeline(&mut self, pipeline: Pipeline) {
        self.0.ops.push(Op::Pipeline(pipeline))
    }
    fn group(&mut self, index: usize, group: Group) {
        self.0.ops.push(Op::Group(index, group))
    }
    fn data(&mut self, bytes: &[u8]) {
        self.0.ops.push(Op::Data(bytes.len(), self.0.kept(bytes)))
    }
    fn vertices(&mut self, stream: usize, buffer: Buffer, offset: u64) {
        self.0.ops.push(Op::Vertices(stream, buffer, offset))
    }
    fn indices(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        self.0.ops.push(Op::Indices(buffer, offset, format))
    }
    fn viewport(&mut self, area: Rect) {
        self.0.ops.push(Op::Viewport(area))
    }
    fn scissor(&mut self, area: Rect) {
        self.0.ops.push(Op::Scissor(area))
    }
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.0.ops.push(Op::Draw {
            vertices,
            instances,
        })
    }
    fn draw_indexed(&mut self, indices: Range<u32>, _base: i32, instances: Range<u32>) {
        self.0.ops.push(Op::DrawIndexed { indices, instances })
    }
    fn draw_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.0.ops.push(Op::DrawIndirect {
            args,
            offset,
            count,
            indexed: false,
        })
    }
    fn draw_indexed_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.0.ops.push(Op::DrawIndirect {
            args,
            offset,
            count,
            indexed: true,
        })
    }
    fn end(mut self) -> NullCommands<'r> {
        self.0.ops.push(Op::End);
        self.0
    }
}

impl<'r> Compute for NullCompute<'r> {
    type Commands = NullCommands<'r>;

    fn pipeline(&mut self, pipeline: ComputePipeline) {
        self.0.ops.push(Op::ComputePipeline(pipeline))
    }
    fn group(&mut self, index: usize, group: Group) {
        self.0.ops.push(Op::Group(index, group))
    }
    fn data(&mut self, bytes: &[u8]) {
        self.0.ops.push(Op::Data(bytes.len(), self.0.kept(bytes)))
    }
    fn dispatch(&mut self, groups: [u32; 3]) {
        self.0.ops.push(Op::Dispatch(groups))
    }
    fn dispatch_indirect(&mut self, args: Buffer, offset: u64) {
        self.0.ops.push(Op::DispatchIndirect { args, offset })
    }
    fn end(mut self) -> NullCommands<'r> {
        self.0.ops.push(Op::End);
        self.0
    }
}

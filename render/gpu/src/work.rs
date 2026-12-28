use crate::{Access, Buffer, Target, Texture};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn of(size: [u32; 2]) -> Self {
        Self {
            x: 0,
            y: 0,
            w: size[0],
            h: size[1],
        }
    }
    pub const fn within(self, other: Self) -> bool {
        self.x >= other.x
            && self.y >= other.y
            && self.x + self.w <= other.x + other.w
            && self.y + self.h <= other.y + other.h
    }
}

/// `before` is what the last barrier said, or `NONE` for a part that nothing
/// ever used. To throw away the content of one that was used, say its last
/// access here and `Load::Undefined` in the pass, or `Begin` for a transient.
/// Every use after a pass that wrote needs one, even with the same access. From
/// a read to the same read, or for a surface, one is a mistake.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Barrier {
    Buffer {
        buffer: Buffer,
        before: Access,
        after: Access,
    },
    Texture {
        texture: Texture,
        mips: (u32, u32),
        layers: (u32, u32),
        before: Access,
        after: Access,
    },
    /// Starts the life of a transient. Its content is undefined afterwards.
    /// `others` is the last use of everything that shares its memory.
    Begin {
        texture: Texture,
        before: Access,
        others: Access,
        after: Access,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Load<C> {
    Keep,
    Clear(C),
    /// The pass writes every pixel it is later read at.
    Undefined,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Keep,
    Discard,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ColorOps {
    pub load: Load<[f32; 4]>,
    pub store: Store,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DepthOps {
    pub load: Load<f32>,
    pub store: Store,
    pub read_only: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct PassDesc<'a> {
    pub name: &'a str,
    pub target: Target,
    pub colors: &'a [ColorOps],
    pub depth: Option<DepthOps>,
    /// The part of the target that the pass touches. Needs `Load::Keep` on
    /// every attachment. The default is the whole target.
    pub area: Option<Rect>,
    pub timer: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IndexFormat {
    U16,
    U32,
}

impl IndexFormat {
    pub const fn bytes(self) -> u64 {
        match self {
            Self::U16 => 2,
            Self::U32 => 4,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct DrawArgs {
    pub vertices: u32,
    pub instances: u32,
    /// 0 for a pipeline without a vertex stream.
    pub first_vertex: u32,
    /// 0 unless the device has `Caps::indirect_first_instance`.
    pub first_instance: u32,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct DrawIndexedArgs {
    pub indices: u32,
    pub instances: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    /// 0 unless the device has `Caps::indirect_first_instance`.
    pub first_instance: u32,
}

impl DrawArgs {
    pub const BYTES: u64 = 16;
    pub fn words(&self) -> [u32; 4] {
        [
            self.vertices,
            self.instances,
            self.first_vertex,
            self.first_instance,
        ]
    }
}
impl DrawIndexedArgs {
    pub const BYTES: u64 = 20;
    pub fn words(&self) -> [u32; 5] {
        [
            self.indices,
            self.instances,
            self.first_index,
            self.base_vertex as u32,
            self.first_instance,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TexturePart {
    pub texture: Texture,
    pub mip: u32,
    pub layer: u32,
    pub origin: [u32; 2],
}

/// Rows of blocks inside a buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BufferImage {
    pub buffer: Buffer,
    pub offset: u64,
    pub row_bytes: u32,
}

impl TexturePart {
    pub fn whole(texture: Texture) -> Self {
        Self {
            texture,
            mip: 0,
            layer: 0,
            origin: [0, 0],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Submission(pub u64);

/// Whether there is an image to draw into. Record the rest of the frame either
/// way. After anything but `Ready` nothing was acquired.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Acquired {
    Ready,
    /// Nothing can be shown now: no window, a hidden one, or no image became
    /// free within a bounded time. Wait a little before the next frame.
    Skip,
    /// The images do not fit the window any more. Call `resize_surface`. Not
    /// every driver tells, so hand on each new size of the window as well.
    Resize,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Timings {
    pub submission: Submission,
    /// Milliseconds from the first command of the submission to its last.
    pub total: f32,
    pub spans: Vec<(u16, f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Created {
    pub buffers: u64,
    pub textures: u64,
    pub layouts: u64,
    pub signatures: u64,
    pub groups: u64,
    pub targets: u64,
    pub pipelines: u64,
    pub late_pipelines: u64,
}

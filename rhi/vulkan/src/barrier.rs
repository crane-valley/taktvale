use crate::{format::aspect, gpu::Gpu};
use ash::vk::{self, AccessFlags as A, PipelineStageFlags as S};
use taktvale_gpu::{Access, Format};

const TESTS: S = S::from_raw(S::EARLY_FRAGMENT_TESTS.as_raw() | S::LATE_FRAGMENT_TESTS.as_raw());
const COLOR: A =
    A::from_raw(A::COLOR_ATTACHMENT_READ.as_raw() | A::COLOR_ATTACHMENT_WRITE.as_raw());
const DEPTH: A = A::from_raw(
    A::DEPTH_STENCIL_ATTACHMENT_READ.as_raw() | A::DEPTH_STENCIL_ATTACHMENT_WRITE.as_raw(),
);
const WRITES: A = A::from_raw(
    A::COLOR_ATTACHMENT_WRITE.as_raw()
        | A::DEPTH_STENCIL_ATTACHMENT_WRITE.as_raw()
        | A::TRANSFER_WRITE.as_raw()
        | A::SHADER_WRITE.as_raw()
        | A::MEMORY_WRITE.as_raw(),
);

/// An attachment that is only read is written all the same: Vulkan 1.1 has no
/// store operation that leaves it alone.
pub fn scope(access: Access, depth: bool) -> (S, A) {
    if access.contains(Access::EXTERNAL) {
        return (S::ALL_COMMANDS, A::MEMORY_READ | A::MEMORY_WRITE);
    }
    let shader = A::SHADER_READ;
    let attached = if depth {
        (TESTS, DEPTH)
    } else {
        (S::COLOR_ATTACHMENT_OUTPUT, COLOR)
    };
    let table = [
        (Access::SAMPLED_VERTEX, S::VERTEX_SHADER, shader),
        (Access::SAMPLED_FRAGMENT, S::FRAGMENT_SHADER, shader),
        (Access::SAMPLED_COMPUTE, S::COMPUTE_SHADER, shader),
        (
            Access::PIXEL_INPUT,
            S::FRAGMENT_SHADER | attached.0,
            A::INPUT_ATTACHMENT_READ | attached.1,
        ),
        (Access::STORAGE_VERTEX, S::VERTEX_SHADER, shader),
        (Access::STORAGE_FRAGMENT, S::FRAGMENT_SHADER, shader),
        (Access::STORAGE_COMPUTE, S::COMPUTE_SHADER, shader),
        (
            Access::CONSTANT,
            S::VERTEX_SHADER | S::FRAGMENT_SHADER | S::COMPUTE_SHADER,
            A::UNIFORM_READ,
        ),
        (Access::VERTEX, S::VERTEX_INPUT, A::VERTEX_ATTRIBUTE_READ),
        (Access::INDEX, S::VERTEX_INPUT, A::INDEX_READ),
        (Access::INDIRECT, S::DRAW_INDIRECT, A::INDIRECT_COMMAND_READ),
        (Access::COPY_SOURCE, S::TRANSFER, A::TRANSFER_READ),
        (Access::DEPTH_READ, TESTS, DEPTH),
        (Access::COLOR, S::COLOR_ATTACHMENT_OUTPUT, COLOR),
        (Access::RESOLVE, S::COLOR_ATTACHMENT_OUTPUT, COLOR),
        (Access::DEPTH_WRITE, TESTS, DEPTH),
        (Access::COPY_TARGET, S::TRANSFER, A::TRANSFER_WRITE),
        (
            Access::STORAGE_WRITE,
            S::COMPUTE_SHADER,
            shader | A::SHADER_WRITE,
        ),
    ];
    let mut out = (S::empty(), A::empty());
    for (ours, stages, access_flags) in table {
        if access.contains(ours) {
            out.0 |= stages;
            out.1 |= access_flags
        }
    }
    out
}

/// Where barriers have brought an image. Every read of a depth texture has the
/// same layout, so that a pass can test against it, sample it and read it as an
/// input at once.
pub fn layout(access: Access, depth: bool) -> vk::ImageLayout {
    use vk::ImageLayout as L;
    match access {
        Access::NONE => L::UNDEFINED,
        Access::COLOR | Access::RESOLVE => L::COLOR_ATTACHMENT_OPTIMAL,
        Access::DEPTH_WRITE => L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        Access::COPY_SOURCE => L::TRANSFER_SRC_OPTIMAL,
        Access::COPY_TARGET => L::TRANSFER_DST_OPTIMAL,
        Access::STORAGE_WRITE | Access::EXTERNAL => L::GENERAL,
        _ if depth => L::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
        _ => L::SHADER_READ_ONLY_OPTIMAL,
    }
}

#[derive(Clone, Copy)]
pub struct Part {
    pub mips: (u32, u32),
    pub layers: (u32, u32),
}

pub fn range(format: Format, part: Part) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: aspect(format),
        base_mip_level: part.mips.0,
        level_count: part.mips.1,
        base_array_layer: part.layers.0,
        layer_count: part.layers.1,
    }
}

#[derive(Default)]
struct Step {
    from: S,
    to: S,
    memory: vk::MemoryBarrier<'static>,
    buffers: Vec<vk::BufferMemoryBarrier<'static>>,
    images: Vec<vk::ImageMemoryBarrier<'static>>,
}

/// Barriers of one call. Those between other stages stay apart, or an upload
/// for the vertex stage would make it wait for the last pass.
#[derive(Default)]
pub struct Batch(Vec<Step>);

impl Batch {
    fn step(&mut self, from: S, to: S) -> &mut Step {
        let from = if from.is_empty() {
            S::TOP_OF_PIPE
        } else {
            from
        };
        let to = if to.is_empty() { S::BOTTOM_OF_PIPE } else { to };
        let known = self.0.iter().position(|s| (s.from, s.to) == (from, to));
        let at = known.unwrap_or_else(|| {
            self.0.push(Step {
                from,
                to,
                ..Default::default()
            });
            self.0.len() - 1
        });
        &mut self.0[at]
    }
    fn memory_between(&mut self, (from, wrote): (S, A), (to, reads): (S, A)) {
        let m = &mut self.step(from, to).memory;
        m.src_access_mask |= wrote & WRITES;
        m.dst_access_mask |= reads
    }
    pub fn buffer(&mut self, before: Access, after: Access) {
        self.memory_between(scope(before, false), scope(after, false))
    }
    pub fn host(&mut self) {
        self.memory_between((S::TRANSFER, A::TRANSFER_WRITE), (S::HOST, A::HOST_READ))
    }
    fn image_between(
        &mut self,
        image: vk::Image,
        range: vk::ImageSubresourceRange,
        (from, wrote, old): (S, A, vk::ImageLayout),
        (to, reads, new): (S, A, vk::ImageLayout),
    ) {
        self.step(from, to).images.push(
            vk::ImageMemoryBarrier::default()
                .src_access_mask(wrote & WRITES)
                .dst_access_mask(reads)
                .old_layout(old)
                .new_layout(new)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(range),
        )
    }
    pub fn texture(
        &mut self,
        image: vk::Image,
        format: Format,
        part: Part,
        before: Access,
        after: Access,
    ) {
        let depth = format.is_depth();
        let side = |a| {
            let (stages, flags) = scope(a, depth);
            (stages, flags, layout(a, depth))
        };
        self.image_between(image, range(format, part), side(before), side(after))
    }
    /// What used the memory before may be another texture, which a barrier of
    /// this one does not reach.
    pub fn begin(
        &mut self,
        image: vk::Image,
        format: Format,
        part: Part,
        others: Access,
        after: Access,
    ) {
        let depth = format.is_depth();
        let (a, b) = (scope(others, false), scope(others, true));
        let from = (a.0 | b.0, a.1 | b.1);
        let to = scope(after, depth);
        self.memory_between(from, to);
        let undefined = vk::ImageLayout::UNDEFINED;
        self.image_between(
            image,
            range(format, part),
            (from.0, from.1, undefined),
            (to.0, to.1, layout(after, depth)),
        )
    }
    pub fn fill(&mut self, image: vk::Image, format: Format, part: Part) {
        self.texture(image, format, part, Access::NONE, Access::COPY_TARGET)
    }
    pub fn acquired(&mut self, image: vk::Image, range: vk::ImageSubresourceRange) {
        let stage = S::COLOR_ATTACHMENT_OUTPUT;
        self.image_between(
            image,
            range,
            (stage, A::empty(), vk::ImageLayout::UNDEFINED),
            (stage, COLOR, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        )
    }

    pub fn shown(&mut self, image: vk::Image, range: vk::ImageSubresourceRange) {
        self.image_between(
            image,
            range,
            (
                S::COLOR_ATTACHMENT_OUTPUT,
                COLOR,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ),
            (
                S::BOTTOM_OF_PIPE,
                A::empty(),
                vk::ImageLayout::PRESENT_SRC_KHR,
            ),
        )
    }

    pub fn release_image(&mut self, m: &Move, image: vk::Image, range: vk::ImageSubresourceRange) {
        if m.from != m.to {
            let b = m.image(image, range).src_access_mask(A::TRANSFER_WRITE);
            self.step(S::TRANSFER, S::empty()).images.push(b)
        }
    }
    pub fn release_buffer(&mut self, m: &Move, buffer: vk::Buffer) {
        if m.from != m.to {
            let b = m.buffer(buffer).src_access_mask(A::TRANSFER_WRITE);
            self.step(S::TRANSFER, S::empty()).buffers.push(b)
        }
    }
    /// The submission waits for the copies at the transfer stage, and these
    /// barriers carry the wait to whoever uses the resource.
    pub fn accept_image(&mut self, m: &Move, image: vk::Image, range: vk::ImageSubresourceRange) {
        let (to, reads) = scope(m.after, m.depth);
        let b = m.image(image, range).dst_access_mask(reads);
        let b = b.src_access_mask(m.wrote());
        self.step(S::TRANSFER, to).images.push(b)
    }
    pub fn accept_buffer(&mut self, m: &Move, buffer: vk::Buffer) {
        let (to, reads) = scope(m.after, false);
        let b = m.buffer(buffer).dst_access_mask(reads);
        let b = b.src_access_mask(m.wrote());
        self.step(S::TRANSFER, to).buffers.push(b)
    }

    pub fn record(self, gpu: &Gpu, list: vk::CommandBuffer) {
        for s in self.0 {
            let global = !(s.memory.src_access_mask | s.memory.dst_access_mask).is_empty();
            let memory = [s.memory];
            // SAFETY: The list is open and outside of a pass, and everything
            // named here is alive.
            unsafe {
                gpu.device.cmd_pipeline_barrier(
                    list,
                    s.from,
                    s.to,
                    vk::DependencyFlags::empty(),
                    if global { &memory } else { &[] },
                    &s.buffers,
                    &s.images,
                )
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Move {
    pub from: u32,
    pub to: u32,
    pub after: Access,
    pub depth: bool,
}
impl Move {
    fn families(&self) -> (u32, u32) {
        if self.from == self.to {
            (vk::QUEUE_FAMILY_IGNORED, vk::QUEUE_FAMILY_IGNORED)
        } else {
            (self.from, self.to)
        }
    }
    fn wrote(&self) -> A {
        if self.from == self.to {
            A::TRANSFER_WRITE
        } else {
            A::empty()
        }
    }
    fn image(
        &self,
        image: vk::Image,
        range: vk::ImageSubresourceRange,
    ) -> vk::ImageMemoryBarrier<'static> {
        let (from, to) = self.families();
        vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(layout(self.after, self.depth))
            .src_queue_family_index(from)
            .dst_queue_family_index(to)
            .image(image)
            .subresource_range(range)
    }
    fn buffer(&self, buffer: vk::Buffer) -> vk::BufferMemoryBarrier<'static> {
        let (from, to) = self.families();
        vk::BufferMemoryBarrier::default()
            .src_queue_family_index(from)
            .dst_queue_family_index(to)
            .buffer(buffer)
            .size(vk::WHOLE_SIZE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_handed_on_waits_for_every_former_user() {
        let part = Part {
            mips: (0, 1),
            layers: (0, 1),
        };
        let others = Access::COLOR | Access::DEPTH_WRITE | Access::SAMPLED_COMPUTE;
        let mut batch = Batch::default();
        let image = vk::Image::null();
        batch.begin(image, Format::Rgba8Unorm, part, others, Access::COLOR);
        let [step] = &batch.0[..] else {
            panic!("{} steps", batch.0.len())
        };
        let writes = A::COLOR_ATTACHMENT_WRITE | A::DEPTH_STENCIL_ATTACHMENT_WRITE;
        assert!(
            step.from
                .contains(S::COLOR_ATTACHMENT_OUTPUT | TESTS | S::COMPUTE_SHADER)
        );
        assert!(step.memory.src_access_mask == writes);
        assert!(step.memory.dst_access_mask == COLOR);
        assert!(step.images[0].src_access_mask == writes);
        assert!(step.images[0].old_layout == vk::ImageLayout::UNDEFINED);
    }

    #[test]
    fn calls_below_the_contract_are_waited_for_beside_other_users() {
        let all = (S::ALL_COMMANDS, A::MEMORY_READ | A::MEMORY_WRITE);
        for other in [Access::NONE, Access::COPY_SOURCE, Access::COLOR] {
            assert!(scope(Access::EXTERNAL | other, false) == all)
        }
    }
}

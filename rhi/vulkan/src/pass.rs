use crate::{
    format::format,
    gpu::{Gpu, fault, lock},
};
use ash::vk::{self, AccessFlags as A, ImageLayout as L, PipelineStageFlags as S};
use taktvale_gpu::{Format, Outputs, Result};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ops {
    pub load: vk::AttachmentLoadOp,
    pub store: vk::AttachmentStoreOp,
}
impl Ops {
    const KEPT: Self = Self {
        load: vk::AttachmentLoadOp::LOAD,
        store: vk::AttachmentStoreOp::STORE,
    };
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub samples: u32,
    pub colors: Vec<(Format, Ops)>,
    pub resolves: Vec<bool>,
    pub depth: Option<(Format, Ops, bool)>,
    pub inputs: Vec<Option<Format>>,
    pub shared: Option<usize>,
}

impl Key {
    /// Passes with the same formats and samples are compatible, whatever the
    /// rest says, so this one is enough for framebuffers and pipelines.
    pub fn of(o: &Outputs) -> Self {
        Self {
            samples: o.samples,
            colors: o.colors.iter().map(|f| (*f, Ops::KEPT)).collect(),
            resolves: vec![],
            depth: o.depth.map(|f| (f, Ops::KEPT, false)),
            inputs: o.inputs.clone(),
            shared: None,
        }
    }
    /// Without STORE_OP_NONE a pass stores what it only reads, and no barrier of
    /// the contract tells the passes around it. Only passes with equal waits are
    /// compatible, so a depth that is written has them too.
    fn own_stores(&self) -> Vec<vk::SubpassDependency> {
        let inputs = || self.inputs.iter().flatten();
        let (mut stages, mut wrote, mut again) = (S::empty(), A::empty(), A::empty());
        if inputs().any(|f| !f.is_depth()) {
            stages |= S::COLOR_ATTACHMENT_OUTPUT;
            wrote |= A::COLOR_ATTACHMENT_WRITE;
            again |= A::COLOR_ATTACHMENT_READ
        }
        if self.depth.is_some() || inputs().any(|f| f.is_depth()) {
            stages |= S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS;
            wrote |= A::DEPTH_STENCIL_ATTACHMENT_WRITE;
            again |= A::DEPTH_STENCIL_ATTACHMENT_READ
        }
        if stages.is_empty() {
            return vec![];
        }
        let before = vk::SubpassDependency {
            src_subpass: vk::SUBPASS_EXTERNAL,
            dst_subpass: 0,
            src_stage_mask: stages | S::FRAGMENT_SHADER,
            dst_stage_mask: stages,
            src_access_mask: wrote,
            dst_access_mask: wrote | again,
            dependency_flags: vk::DependencyFlags::empty(),
        };
        let after = vk::SubpassDependency {
            src_subpass: 0,
            dst_subpass: vk::SUBPASS_EXTERNAL,
            src_stage_mask: stages,
            dst_stage_mask: S::FRAGMENT_SHADER,
            src_access_mask: wrote,
            dst_access_mask: A::INPUT_ATTACHMENT_READ | A::SHADER_READ,
            dependency_flags: vk::DependencyFlags::empty(),
        };
        vec![before, after]
    }
}

fn attachment(f: Format, samples: u32, ops: Ops, layout: L) -> vk::AttachmentDescription {
    vk::AttachmentDescription {
        format: format(f),
        samples: vk::SampleCountFlags::from_raw(samples),
        load_op: ops.load,
        store_op: ops.store,
        stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
        stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
        initial_layout: layout,
        final_layout: layout,
        ..Default::default()
    }
}

impl Gpu {
    pub fn store_unwritten(&self) -> vk::AttachmentStoreOp {
        if self.known.store_none.is_some() {
            vk::AttachmentStoreOp::NONE
        } else {
            vk::AttachmentStoreOp::STORE
        }
    }
    pub fn pass(&self, key: &Key) -> Result<vk::RenderPass> {
        let mut passes = lock(&self.passes);
        if let Some(known) = passes.get(key) {
            return Ok(*known);
        }
        let mut all = vec![];
        let mut add = |f, samples, ops, layout| {
            all.push(attachment(f, samples, ops, layout));
            vk::AttachmentReference {
                attachment: all.len() as u32 - 1,
                layout,
            }
        };
        let nothing = vk::AttachmentReference {
            attachment: vk::ATTACHMENT_UNUSED,
            layout: L::UNDEFINED,
        };
        let target = L::COLOR_ATTACHMENT_OPTIMAL;
        let colors: Vec<_> = key
            .colors
            .iter()
            .map(|&(f, ops)| add(f, key.samples, ops, target))
            .collect();
        let depth = key.depth.map(|(f, ops, read_only)| {
            let layout = if read_only {
                L::DEPTH_STENCIL_READ_ONLY_OPTIMAL
            } else {
                L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
            };
            add(f, key.samples, ops, layout)
        });
        let read = Ops {
            store: self.store_unwritten(),
            ..Ops::KEPT
        };
        let mut inputs = vec![];
        for (i, input) in key.inputs.iter().enumerate() {
            inputs.push(match input {
                Some(_) if key.shared == Some(i) => depth.unwrap_or(nothing),
                Some(f) if f.is_depth() => add(*f, 1, read, L::DEPTH_STENCIL_READ_ONLY_OPTIMAL),
                Some(f) => add(*f, 1, read, L::SHADER_READ_ONLY_OPTIMAL),
                None => nothing,
            })
        }
        let filled = Ops {
            load: vk::AttachmentLoadOp::DONT_CARE,
            ..Ops::KEPT
        };
        let resolves: Vec<_> = key
            .resolves
            .iter()
            .zip(&key.colors)
            .map(|(yes, &(f, _))| {
                if *yes {
                    add(f, 1, filled, target)
                } else {
                    nothing
                }
            })
            .collect();
        let mut step = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&colors)
            .input_attachments(&inputs);
        if key.resolves.contains(&true) {
            step = step.resolve_attachments(&resolves)
        }
        if let Some(depth) = &depth {
            step = step.depth_stencil_attachment(depth)
        }
        let waits = if self.known.store_none.is_some() {
            vec![]
        } else {
            key.own_stores()
        };
        let steps = [step];
        let info = vk::RenderPassCreateInfo::default()
            .attachments(&all)
            .subpasses(&steps)
            .dependencies(&waits);
        self.count();
        // SAFETY: Every structure outlives the call.
        let pass = unsafe { self.device.create_render_pass(&info, None) }
            .map_err(|e| fault("render pass", e))?;
        passes.insert(key.clone(), pass);
        Ok(pass)
    }
}

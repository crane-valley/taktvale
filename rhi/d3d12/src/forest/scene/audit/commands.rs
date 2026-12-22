use super::super::trace::Trace;
use super::*;
use crate::resource::observe_transition;

type Handle = D3D12_CPU_DESCRIPTOR_HANDLE;

/// Only mutable target commands go through this observer. Mesh and static
/// asset transfers have their own lifetimes and may use implicit promotion.
#[derive(Clone, Copy)]
pub(crate) struct Recording<'a> {
    list: &'a ID3D12GraphicsCommandList,
    trace: Option<&'a Trace>,
}

impl<'a> Recording<'a> {
    pub fn new(list: &'a ID3D12GraphicsCommandList, trace: Option<&'a Trace>) -> Self {
        Self { list, trace }
    }

    fn inspect(self, f: impl FnOnce(&mut Audit) -> Result<()>) {
        if let Some(trace) = self.trace {
            trace.inspect(f);
        }
    }

    pub fn transition(self, resource: &ID3D12Resource, before: State, after: State) {
        observe_transition(
            self.list,
            resource,
            before,
            after,
            |raw, range, from, to| {
                self.inspect(|audit| audit.barrier(audit.lookup(raw)?, range, from, to));
            },
        );
    }

    pub fn targets(self, colours: &[Handle], depth: Option<Handle>) {
        self.inspect(|audit| {
            audit.outputs.clear();
            for colour in colours {
                let access = audit.view_use(*colour)?;
                ensure!(access.2 == CLEAR_COLOUR, "Unexpected colour target");
                audit.outputs.push(access);
            }
            if let Some(d) = depth {
                let access = audit.view_use(d)?;
                ensure!(
                    matches!(access.2, CLEAR_DEPTH | DEPTH_TEST),
                    "Unexpected depth target"
                );
                audit.outputs.push(access);
            }
            Ok(())
        });
        // SAFETY: All views belong to persistent heaps. The slice and the
        // optional DSV remain live for the duration of the call.
        unsafe {
            self.list.OMSetRenderTargets(
                colours.len() as u32,
                (!colours.is_empty()).then_some(colours.as_ptr()),
                false,
                depth.as_ref().map(std::ptr::from_ref),
            );
        }
    }

    pub fn clear_depth(self, depth: Handle) {
        self.inspect(|a| a.clear(depth, CLEAR_DEPTH));
        // SAFETY: All writable depth views here are D32 with no stencil plane.
        unsafe {
            self.list
                .ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
        }
    }

    pub fn clear_colour(self, colour: Handle) {
        self.inspect(|a| a.clear(colour, CLEAR_COLOUR));
        // SAFETY: The caller transitioned this live RTV before the clear.
        unsafe {
            self.list
                .ClearRenderTargetView(colour, &[0., 0., 0., 1.], None);
        }
    }

    pub fn copy_wind(self, dest: &ID3D12Resource, source: &ID3D12Resource) {
        self.inspect(|a| {
            ensure!(a.wind_copy.is_none(), "Multiple history copies");
            a.issue(&[
                (a.lookup(source)?, Region::Whole, COPY_FROM),
                (a.lookup(dest)?, Region::Whole, COPY_TO),
            ])?;
            a.wind_copy = Some(a.commands);
            Ok(())
        });
        // SAFETY: Both volumes have identical layouts and live on this direct queue.
        unsafe {
            self.list.CopyResource(dest, source);
        }
    }

    pub fn wind_upload(self, dest: &ID3D12Resource) {
        self.inspect(|a| {
            ensure!(a.wind_upload.is_none(), "Multiple wind uploads");
            a.issue(&[(a.lookup(dest)?, Region::Whole, COPY_TO)])?;
            a.wind_upload = Some(a.commands);
            Ok(())
        });
    }

    pub fn resolve(self, dest: &ID3D12Resource, source: &ID3D12Resource) {
        self.inspect(|a| {
            a.issue(&[
                (a.lookup(source)?, Region::Whole, RESOLVE_FROM),
                (a.lookup(dest)?, Region::Whole, RESOLVE_TO),
            ])
        });
        // SAFETY: Equal extents, typed RGBA16F, four samples into one.
        unsafe {
            self.list.ResolveSubresource(dest, 0, source, 0, HDR);
        }
    }

    pub fn present(self, raw: &ID3D12Resource) {
        self.inspect(|a| a.issue(&[(a.lookup(raw)?, Region::Whole, PRESENT)]));
    }

    pub fn readback(
        self,
        device: &ID3D12Device,
        raw: &ID3D12Resource,
    ) -> Result<transfer::Readback> {
        self.inspect(|a| a.issue(&[(a.lookup(raw)?, Region::Whole, COPY_FROM)]));
        transfer::readback(device, self.list, raw, 0, 1)
    }
}

impl Audit {
    fn view_use(&self, handle: Handle) -> Result<Access> {
        self.views
            .get(&handle.ptr)
            .copied()
            .context("Undeclared forest target descriptor")
    }

    fn clear(&mut self, handle: Handle, expected: Usage) -> Result<()> {
        let access = self.view_use(handle)?;
        ensure!(access.2 == expected, "Wrong kind of forest clear");
        self.issue(&[access])
    }
}

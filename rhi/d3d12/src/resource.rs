use anyhow::{Context, Result, ensure};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

pub(crate) fn allocate(
    device: &ID3D12Device,
    heap: D3D12_HEAP_TYPE,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    clear: Option<&D3D12_CLEAR_VALUE>,
) -> Result<ID3D12Resource> {
    let props = D3D12_HEAP_PROPERTIES {
        Type: heap,
        CreationNodeMask: 1,
        VisibleNodeMask: 1,
        ..Default::default()
    };
    let mut resource: Option<ID3D12Resource> = None;
    // SAFETY: Live descriptions are passed by reference. The device initializes
    // the typed output only after checking resource flags, size and clear format.
    unsafe {
        device
            .CreateCommittedResource(
                &props,
                D3D12_HEAP_FLAG_NONE,
                desc,
                state,
                clear.map(std::ptr::from_ref),
                &mut resource,
            )
            .with_context(|| {
                format!(
                    "Allocating {:?} {}x{} format {}",
                    desc.Dimension, desc.Width, desc.Height, desc.Format.0
                )
            })?;
    }
    resource.context("Missing D3D12 committed resource")
}

pub(crate) fn buffer(
    device: &ID3D12Device,
    bytes: u64,
    heap: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Result<ID3D12Resource> {
    ensure!(
        bytes > 0 && bytes <= isize::MAX as u64,
        "Invalid D3D12 buffer length"
    );
    allocate(
        device,
        heap,
        &D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        },
        state,
        None,
    )
}

pub(crate) fn transition(
    list: &ID3D12GraphicsCommandList,
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    observe_transition(list, res, before, after, |_, _, _, _| {});
}

pub(crate) fn observe_transition(
    list: &ID3D12GraphicsCommandList,
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
    observe: impl FnOnce(&ID3D12Resource, u32, D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES),
) {
    if before == after {
        return;
    }
    let mut barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(res.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    // SAFETY: This is the active union member. Release just the temporary
    // reference once recording has consumed it. The owner retains the resource.
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&barrier));
        let transition = &mut *barrier.Anonymous.Transition;
        let raw = ManuallyDrop::take(&mut transition.pResource).expect("Transition resource");
        observe(
            &raw,
            transition.Subresource,
            transition.StateBefore,
            transition.StateAfter,
        );
    }
}

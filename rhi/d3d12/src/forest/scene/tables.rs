use super::super::pipeline::Bindings;
use super::*;

pub(super) type Handle = D3D12_GPU_DESCRIPTOR_HANDLE;
pub(super) struct Tables {
    pub heap: Heap,
    pub shadow: Vec<Handle>,
    pub model: Vec<[Handle; 3]>,
    pub light: [Handle; 3],
    pub sky: Handle,
    pub simulate: [Handle; IN_FLIGHT],
    pub particle_output: Handle,
    pub fire: Handle,
    pub post: [PostTables; 2],
    pub focus: Handle,
}

#[derive(Clone, Copy)]
pub(super) struct PostTables {
    pub accumulate: Option<Handle>,
    pub scatter: Handle,
    pub develop: Handle,
}

fn raw_srv(d: &ID3D12Device, buffer: &ID3D12Resource, to: D3D12_CPU_DESCRIPTOR_HANDLE) {
    // SAFETY: Both job and sprite buffers are complete 32-bit words.
    // The view covers the resource and carries no structured stride.
    unsafe {
        let mut desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            ..Default::default()
        };
        desc.Anonymous.Buffer = D3D12_BUFFER_SRV {
            NumElements: (buffer.GetDesc().Width / 4) as u32,
            Flags: D3D12_BUFFER_SRV_FLAG_RAW,
            ..Default::default()
        };
        d.CreateShaderResourceView(buffer, Some(&desc), to);
    }
}

impl Tables {
    pub fn new(d: &ID3D12Device, assets: &Assets, slots: &[SlotData], t: &Targets) -> Result<Self> {
        let trail = *assets
            .by_name
            .get("trail")
            .context("Missing trail material")?;
        ensure!(
            assets.sets[trail].maps[0].desc.DepthOrArraySize == 4,
            "Missing soil layers"
        );
        let sky_map = assets.sky.as_ref().context("Missing HDR sky")?;
        let ambient = assets.ambient.as_ref().context("Missing terrain field")?;
        let heap = Heap::new(
            d,
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            // Each material needs two shadow SRVs and three scene tables
            // with up to ten SRVs each. The remaining tables are shared.
            96 + 32 * assets.sets.len() as u32,
        )?;
        let mut next = 0;
        // Allocate immutable tables in root-signature order. The three GI
        // choices coexist so a toggle never overwrites an in-flight SRV.
        let mut table = |pass: Pass, material: usize, gi: usize, slot: usize| -> Handle {
            let first = heap.gpu(next);
            for r in Bindings::for_pass(pass).srvs {
                let to = heap.cpu(next);
                next += 1;
                match (r.space, r.register) {
                    (0, 1) => sky_map.srv(d, to, false),
                    (0, 3) => t.sun.texture.srv(d, to, true),
                    (0, 5) => ambient.srv(d, to, false),
                    (0, 7) => t.local.texture.srv(d, to, true),
                    (0, 25) => t.wind.texture.srv(d, to, false),
                    (0, 30) => t
                        .history
                        .as_ref()
                        .expect("Wind tracking")
                        .wind
                        .texture
                        .srv(d, to, false),
                    (2, 3) => t
                        .history
                        .as_ref()
                        .expect("Motion target")
                        .motion
                        .image
                        .texture
                        .srv(d, to, false),
                    (0, 27) => raw_srv(d, &slots[slot].jobs, to),
                    (0, 29) => raw_srv(d, &t.sprites, to),
                    (1, i @ 0..=2) => assets.sets[material].maps[i as usize].srv(d, to, true),
                    (1, 4) if pass == Pass::Focus => t.film.image.texture.srv(d, to, false),
                    (1, 4) if pass == Pass::Accumulate => t.hdr.texture.srv(d, to, false),
                    (1, 4) => {
                        if let Some(pair) = &t.history {
                            pair.colour[slot].image.texture.srv(d, to, false)
                        } else {
                            t.hdr.texture.srv(d, to, false)
                        }
                    }
                    (2, 1) => t.history.as_ref().expect("Previous frame").colour[slot ^ 1]
                        .image
                        .texture
                        .srv(d, to, false),
                    (1, 5) => t.depth.texture.srv(d, to, false),
                    (1, 6) => t.reflection.image.texture.srv(d, to, false),
                    (1, 7) => t.glow.image.texture.srv(d, to, false),
                    (2, 0) => t.bounce[gi].image.texture.srv(d, to, false),
                    _ => unreachable!("Unmapped forest register {r:?}"),
                }
            }
            first
        };
        let mut shadow = Vec::new();
        let mut model = Vec::new();
        for material in 0..assets.sets.len() {
            shadow.push(table(Pass::Shadow, material, 0, 0));
            model.push(std::array::from_fn(|gi| {
                table(
                    if t.history.is_some() {
                        Pass::TrackPlants
                    } else {
                        Pass::Scene
                    },
                    material,
                    gi,
                    0,
                )
            }));
        }
        let light = [
            table(Pass::BounceSource, trail, 0, 0),
            table(Pass::Gather, 0, 0, 0),
            table(Pass::ReturnLight, 0, 1, 0),
        ];
        let sky = table(Pass::Sky, 0, 0, 0);
        let simulate = std::array::from_fn(|i| table(Pass::SimulateEffects, 0, 0, i));
        let fire = table(Pass::Embers, 0, 0, 0);
        let mut post = |i| PostTables {
            accumulate: t.history.as_ref().map(|_| table(Pass::Accumulate, 0, 0, i)),
            scatter: table(Pass::Scatter, 0, 0, i),
            develop: table(Pass::Finish, 0, 0, i),
        };
        let first = post(0);
        let post = [first, if t.history.is_some() { post(1) } else { first }];
        let focus = table(Pass::Focus, 0, 0, 0);
        let particle_output = heap.gpu(next);
        let mut view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            ..Default::default()
        };
        view.Anonymous.Buffer = D3D12_BUFFER_UAV {
            NumElements: MAX_SPRITES * (SPRITE_BYTES as u32 / 4),
            Flags: D3D12_BUFFER_UAV_FLAG_RAW,
            ..Default::default()
        };
        // SAFETY: The raw output is allocated with ALLOW_UNORDERED_ACCESS
        // for exactly this many words, without an append counter.
        unsafe {
            d.CreateUnorderedAccessView(&t.sprites, None, Some(&view), heap.cpu(next));
        }
        Ok(Self {
            heap,
            shadow,
            model,
            light,
            sky,
            simulate,
            particle_output,
            fire,
            post,
            focus,
        })
    }
}

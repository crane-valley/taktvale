use super::super::pipeline::Bindings;
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Handle {
    pub raw: D3D12_GPU_DESCRIPTOR_HANDLE,
    tag: Tag,
}

impl Handle {
    pub fn sources(
        self,
        registers: &[super::super::pipeline::Register],
    ) -> Option<impl Iterator<Item = Source> + '_> {
        let created = Bindings::for_pass(self.tag.pass).srvs;
        created.starts_with(registers).then_some(
            registers
                .iter()
                .map(move |r| self.tag.source(r.space, r.register)),
        )
    }
}

#[derive(Clone, Copy)]
struct Tag {
    pass: Pass,
    material: u8,
    normal_source: u8,
    gi: u8,
    slot: u8,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Source {
    Sky,
    Sun,
    Ambient,
    Local,
    Wind,
    PreviousWind,
    Motion,
    Jobs(u8),
    Sprites,
    Material(u8, u8),
    Film,
    Hdr,
    HistoryColour(u8),
    Depth,
    Reflection,
    Glow,
    Bounce(u8),
}

impl Source {
    pub fn physical(self, temporal: bool) -> Self {
        match self {
            Self::HistoryColour(_) if !temporal => Self::Hdr,
            _ => self,
        }
    }
}

impl Tag {
    fn source(self, space: u32, register: u32) -> Source {
        match (space, register) {
            (0, 1) => Source::Sky,
            (0, 3) => Source::Sun,
            (0, 5) => Source::Ambient,
            (0, 7) => Source::Local,
            (0, 25) => Source::Wind,
            (0, 30) => Source::PreviousWind,
            (2, 3) => Source::Motion,
            (0, 27) => Source::Jobs(self.slot),
            (0, 29) => Source::Sprites,
            (1, 1) => Source::Material(self.normal_source, 1),
            (1, i @ (0 | 2)) => Source::Material(self.material, i as u8),
            (1, 4) if self.pass == Pass::Focus => Source::Film,
            (1, 4) if self.pass == Pass::Accumulate => Source::Hdr,
            (1, 4) => Source::HistoryColour(self.slot),
            (2, 1) => Source::HistoryColour(self.slot ^ 1),
            (1, 5) => Source::Depth,
            (1, 6) => Source::Reflection,
            (1, 7) => Source::Glow,
            (2, 0) => Source::Bounce(self.gi),
            _ => unreachable!("Unmapped forest register ({space}, {register})"),
        }
    }
}
pub(super) struct Tables {
    pub heap: Heap,
    pub shadow: Vec<Handle>,
    pub model: Vec<[Handle; 3]>,
    pub light: [Handle; 3],
    pub sky: Handle,
    pub simulate: [Handle; IN_FLIGHT],
    pub particle_output: D3D12_GPU_DESCRIPTOR_HANDLE,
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
            let tag = Tag {
                pass,
                material: material as u8,
                normal_source: assets.sets[material].normal_source,
                gi: gi as u8,
                slot: slot as u8,
            };
            let first = heap.gpu(next);
            for r in Bindings::for_pass(pass).srvs {
                let to = heap.cpu(next);
                next += 1;
                match tag
                    .source(r.space, r.register)
                    .physical(t.history.is_some())
                {
                    Source::Sky => sky_map.srv(d, to, false),
                    Source::Sun => t.sun.texture.srv(d, to, true),
                    Source::Ambient => ambient.srv(d, to, false),
                    Source::Local => t.local.texture.srv(d, to, true),
                    Source::Wind => t.wind.texture.srv(d, to, false),
                    Source::PreviousWind => t
                        .history
                        .as_ref()
                        .expect("Wind tracking")
                        .wind
                        .texture
                        .srv(d, to, false),
                    Source::Motion => t
                        .history
                        .as_ref()
                        .expect("Motion target")
                        .motion
                        .image
                        .texture
                        .srv(d, to, false),
                    Source::Jobs(i) => raw_srv(d, &slots[usize::from(i)].jobs, to),
                    Source::Sprites => raw_srv(d, &t.sprites, to),
                    Source::Material(material, i) => {
                        assets.sets[usize::from(material)].maps[usize::from(i)].srv(d, to, true)
                    }
                    Source::Film => t.film.image.texture.srv(d, to, false),
                    Source::Hdr => t.hdr.texture.srv(d, to, false),
                    Source::HistoryColour(i) => t.history.as_ref().expect("History colour").colour
                        [usize::from(i)]
                    .image
                    .texture
                    .srv(d, to, false),
                    Source::Depth => t.depth.texture.srv(d, to, false),
                    Source::Reflection => t.reflection.image.texture.srv(d, to, false),
                    Source::Glow => t.glow.image.texture.srv(d, to, false),
                    Source::Bounce(i) => t.bounce[usize::from(i)].image.texture.srv(d, to, false),
                }
            }
            Handle { raw: first, tag }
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

#[cfg(test)]
mod graph_bindings_tests {
    use super::*;

    fn handle(pass: Pass, slot: u8) -> Handle {
        Handle {
            raw: D3D12_GPU_DESCRIPTOR_HANDLE { ptr: 0 },
            tag: Tag {
                pass,
                material: 3,
                normal_source: 3,
                gi: 2,
                slot,
            },
        }
    }

    #[test]
    fn only_the_normal_channel_uses_the_shared_resource() {
        let mut foliage = handle(Pass::TrackPlants, 0);
        foliage.tag.normal_source = 1;
        let used: Vec<_> = foliage
            .sources(Bindings::for_pass(Pass::Reflection).srvs)
            .unwrap()
            .filter(|s| matches!(s, Source::Material(..)))
            .collect();
        assert_eq!(
            used,
            [
                Source::Material(3, 0),
                Source::Material(1, 1),
                Source::Material(3, 2)
            ]
        );
    }

    #[test]
    fn graph_uses_the_shader_prefix_of_the_bound_descriptor_table() {
        let reflection = Bindings::for_pass(Pass::Reflection);
        let used: Vec<_> = handle(Pass::TrackPlants, 0)
            .sources(reflection.srvs)
            .unwrap()
            .collect();
        assert!(used.contains(&Source::Material(3, 0)));
        assert!(used.contains(&Source::Bounce(2)));
        assert!(used.contains(&Source::Wind));
        assert!(!used.contains(&Source::PreviousWind));

        let tracked = Bindings::for_pass(Pass::TrackPlants);
        assert!(handle(Pass::Scene, 0).sources(tracked.srvs).is_none());
    }

    #[test]
    fn graph_sources_follow_actual_history_ping_pong_and_disabled_fallback() {
        for i in 0..2 {
            let accum = Bindings::for_pass(Pass::Accumulate);
            let sources: Vec<_> = handle(Pass::Accumulate, i)
                .sources(accum.srvs)
                .unwrap()
                .collect();
            assert_eq!(
                sources,
                [
                    Source::Hdr,
                    Source::Depth,
                    Source::HistoryColour(i ^ 1),
                    Source::Motion
                ]
            );

            let finish = Bindings::for_pass(Pass::Finish);
            let sources: Vec<_> = handle(Pass::Finish, i)
                .sources(finish.srvs)
                .unwrap()
                .collect();
            assert!(sources.contains(&Source::HistoryColour(i)));
            assert!(
                sources
                    .into_iter()
                    .map(|s| s.physical(false))
                    .any(|s| s == Source::Hdr)
            );
        }
    }
}

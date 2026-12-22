//! An ordered stream of page bindings and indexed commands. Each contiguous
//! material run inherits the same root arguments and slot 1 instance binding.
use super::*;

const STRIDE: usize = 56;
const LIMIT: usize = 1 << 17;
const MIN_RUN: u32 = 4;
const _: () = assert!(MIN_RUN >= 2);

fn signature(device: &ID3D12Device) -> Result<ID3D12CommandSignature> {
    let args = [
        D3D12_INDIRECT_ARGUMENT_DESC {
            Type: D3D12_INDIRECT_ARGUMENT_TYPE_VERTEX_BUFFER_VIEW,
            Anonymous: D3D12_INDIRECT_ARGUMENT_DESC_0 {
                VertexBuffer: D3D12_INDIRECT_ARGUMENT_DESC_0_5 { Slot: 0 },
            },
        },
        D3D12_INDIRECT_ARGUMENT_DESC {
            Type: D3D12_INDIRECT_ARGUMENT_TYPE_INDEX_BUFFER_VIEW,
            ..Default::default()
        },
        D3D12_INDIRECT_ARGUMENT_DESC {
            Type: D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
            ..Default::default()
        },
    ];
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: STRIDE as u32,
        NumArgumentDescs: args.len() as u32,
        pArgumentDescs: args.as_ptr(),
        NodeMask: 0,
    };
    let mut result = None;
    // SAFETY: The three argument descriptions outlive the call. No root
    // arguments change, so the command signature is independent of the PSO.
    unsafe {
        device.CreateCommandSignature(&desc, None, &mut result)?;
    }
    result.context("Missing forest command signature")
}

fn encode(p: &Packet) -> [u8; STRIDE] {
    // D3D12 packs the views and arguments tightly. Only the tail is padded,
    // keeping both GPU virtual addresses 8-byte aligned in each record.
    let mut out = [0; STRIDE];
    out[0..8].copy_from_slice(&p.vb.BufferLocation.to_le_bytes());
    out[8..12].copy_from_slice(&p.vb.SizeInBytes.to_le_bytes());
    out[12..16].copy_from_slice(&p.vb.StrideInBytes.to_le_bytes());
    out[16..24].copy_from_slice(&p.ib.BufferLocation.to_le_bytes());
    out[24..28].copy_from_slice(&p.ib.SizeInBytes.to_le_bytes());
    out[28..32].copy_from_slice(&p.ib.Format.0.to_le_bytes());
    out[32..36].copy_from_slice(&(p.ib.SizeInBytes / 4).to_le_bytes());
    out[36..40].copy_from_slice(&(p.instances.end - p.instances.start).to_le_bytes());
    // StartIndexLocation and BaseVertexLocation are zero for a page slice.
    out[48..52].copy_from_slice(&p.instances.start.to_le_bytes());
    out
}

struct Run {
    packet: usize,
    first: u32,
    count: u32,
}

#[derive(Default)]
struct Plan {
    bytes: Vec<[u8; STRIDE]>,
    runs: [Vec<Run>; 5],
    views: [[u32; 3]; 5],
}

impl Plan {
    fn prepare(&mut self, packets: &[Packets; 5], reflect: bool, lights: bool) -> Result<()> {
        self.bytes.clear();
        for (i, view) in packets.iter().enumerate() {
            let runs = &mut self.runs[i];
            runs.clear();
            self.views[i] = [0; 3];
            if i == 1 && !reflect || i == 4 && !lights {
                continue;
            }
            let base = self.bytes.len();
            ensure!(
                view.bins.iter().map(Vec::len).sum::<usize>() <= LIMIT,
                "Forest indirect view limit exceeded"
            );
            let mut items = view.bins.iter().flatten().peekable();
            let mut packet = 0;
            while let Some(p) = items.next() {
                let source = items.clone();
                let mut count = 1u32;
                while items
                    .next_if(|q| q.material == p.material && q.class == p.class)
                    .is_some()
                {
                    count += 1;
                }
                if count >= MIN_RUN {
                    ensure!(
                        self.bytes.len() + count as usize <= LIMIT,
                        "Forest indirect record limit exceeded"
                    );
                    runs.push(Run {
                        packet,
                        first: self.bytes.len() as u32,
                        count,
                    });
                    self.bytes.push(encode(p));
                    self.bytes
                        .extend(source.take(count as usize - 1).map(encode));
                }
                packet += count as usize;
            }
            let faces = if i == 4 { 12 } else { 1 };
            let encoded = (self.bytes.len() - base) as u32;
            self.views[i] = [
                packet as u32 * faces,
                runs.len() as u32 * faces,
                (packet as u32 - encoded) * faces,
            ];
        }
        Ok(())
    }
}

#[derive(Default)]
struct Storage {
    buffer: Option<ID3D12Resource>,
    capacity: usize,
}

pub(in crate::forest::scene) struct Indirect {
    signature: ID3D12CommandSignature,
    uploads: [Storage; IN_FLIGHT],
    plan: Plan,
}

impl Indirect {
    pub(in crate::forest::scene) fn new(d: &ID3D12Device) -> Result<Self> {
        Ok(Self {
            signature: signature(d)?,
            uploads: Default::default(),
            plan: Plan::default(),
        })
    }
    pub(super) fn upload(
        &mut self,
        d: &ID3D12Device,
        slot: usize,
        packets: &[Packets; 5],
        reflect: bool,
        lights: bool,
    ) -> Result<()> {
        self.plan.prepare(packets, reflect, lights)?;
        let data = self.plan.bytes.as_flattened();
        if !data.is_empty() {
            let entry = &mut self.uploads[slot];
            if data.len() > entry.capacity {
                let capacity = data.len().next_power_of_two().max(65536);
                entry.buffer = Some(data::arena(d, capacity)?);
                entry.capacity = capacity;
            }
            data::fill(
                entry.buffer.as_ref().context("Missing command buffer")?,
                data,
            )?;
        }
        Ok(())
    }
    pub(in crate::forest::scene) fn stats(&self) -> Value {
        let counts = |[indexed, calls, direct]: [u32; 3]| json!({"indexed":indexed,"execute_indirect":calls,"draw_indexed":direct});
        let [scene, reflection, near, far, local] = self.plan.views.map(counts);
        json!({"main":scene,"reflection":reflection,"near_shadow":near,"far_shadow":far,"local_shadow":local,
            "upload_bytes":self.plan.bytes.len()*STRIDE,
            "capacity_bytes":self.uploads.iter().map(|s|s.capacity).sum::<usize>()})
    }

    pub(super) fn cursor(&self, slot: usize, view: usize) -> Cursor<'_> {
        Cursor {
            runs: &self.plan.runs[view.min(4)],
            signature: &self.signature,
            buffer: self.uploads[slot].buffer.as_ref(),
        }
    }
}

pub(super) struct Cursor<'a> {
    runs: &'a [Run],
    signature: &'a ID3D12CommandSignature,
    buffer: Option<&'a ID3D12Resource>,
}

impl Cursor<'_> {
    pub(super) fn execute(&mut self, packet: usize, list: &List) -> Option<usize> {
        let (r, rest) = self.runs.split_first()?;
        if packet != r.packet {
            return None;
        }
        self.runs = rest;
        let buffer = self.buffer.expect("Uploaded commands");
        // SAFETY: The retired slot holds every complete, ordered record
        // for this material run. Page lifetimes match direct submission.
        // The signature resets slot 0 and the index buffer, preserving slot 1.
        unsafe {
            list.ExecuteIndirect(
                self.signature,
                r.count,
                buffer,
                u64::from(r.first) * STRIDE as u64,
                None,
                0,
            );
        }
        Some(r.count as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(material: usize, first: u32, class: SurfaceClass) -> Packet {
        Packet {
            source: first,
            vb: D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: 0x1234_5678_9abc_def0,
                SizeInBytes: 360,
                StrideInBytes: 36,
            },
            ib: D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: 0x1122_3344_5566_7788,
                SizeInBytes: 24,
                Format: DXGI_FORMAT_R32_UINT,
            },
            material,
            instances: first..first + 3,
            class,
        }
    }
    #[test]
    fn packs_full_addresses_and_nonzero_instance_start() {
        let bytes = encode(&packet(0, 73, SurfaceClass::Terrain));
        let words = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                0x9abc_def0,
                0x1234_5678,
                360,
                36,
                0x5566_7788,
                0x1122_3344,
                24,
                42,
                6,
                3,
                0,
                0,
                73,
                0
            ]
        );
    }
    #[test]
    fn split_runs_skip_only_their_own_packets() -> Result<()> {
        let mut views: [Packets; 5] = Default::default();
        let mut v = Vec::new();
        let mut expected = Vec::new();
        for i in 1..=17u32 {
            for j in 0..i {
                let first = i * 64 + j;
                v.push(packet((i % 2) as usize, first, SurfaceClass::Prop));
                expected.push(first);
            }
        }
        views[0].bins = v.into_iter().map(|item| vec![item]).collect();
        let mut p = Plan::default();
        p.prepare(&views, false, false)?;
        let mut rebuilt = Vec::new();
        let mut packets = views[0].bins.iter().flatten().enumerate();
        let mut runs = p.runs[0].iter().peekable();
        while let Some((i, head)) = packets.next() {
            if let Some(r) = runs.next_if(|r| r.packet == i) {
                rebuilt.extend(
                    p.bytes[r.first as usize..][..r.count as usize]
                        .iter()
                        .map(|row| u32::from_le_bytes(row[48..52].try_into().unwrap())),
                );
                assert!(packets.nth(r.count as usize - 2).is_some());
            } else {
                rebuilt.push(head.instances.start);
            }
        }
        assert_eq!(rebuilt, expected);
        assert!(runs.next().is_none());
        assert_eq!(p.views[0], [153, 14, 6]);
        Ok(())
    }
    #[test]
    fn consecutive_runs_preserve_order_and_do_not_span_views() -> Result<()> {
        use SurfaceClass::*;
        let mut views: [Packets; 5] = Default::default();
        views[0].bins = vec![
            vec![packet(5, 12, Prop), packet(5, 32, Prop)],
            vec![],
            vec![
                packet(5, 71, Prop),
                packet(5, 80, Prop),
                packet(5, 19, Plants),
                packet(6, 5, Plants),
                packet(5, 1, Prop),
            ],
        ];
        views[1].bins = vec![vec![packet(5, 0, Prop)]];
        views[4].bins = vec![vec![
            packet(2, 14, Prop),
            packet(6, 84, Prop),
            packet(6, 88, Prop),
            packet(6, 91, Prop),
            packet(6, 97, Prop),
        ]];
        let mut p = Plan::default();
        p.prepare(&views, true, true)?;
        let order = p
            .bytes
            .iter()
            .map(|row| u32::from_le_bytes(row[48..52].try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(order, [12, 32, 71, 80, 84, 88, 91, 97]);
        assert_eq!(
            p.views,
            [[7, 1, 3], [1, 0, 1], [0; 3], [0; 3], [60, 12, 12]]
        );
        assert_eq!(p.runs[0][0].count, 4);
        assert_eq!(p.runs[4][0].first, 4);
        assert_eq!(p.runs[4][0].packet, 1);
        p.prepare(&views, false, false)?;
        assert_eq!(p.bytes.len(), 4);
        assert!(p.runs[1..].iter().all(Vec::is_empty));
        assert_eq!(p.views[4], [0; 3]);
        p.prepare(&Default::default(), false, true)?;
        assert!(p.bytes.is_empty() && p.runs.iter().all(Vec::is_empty));
        Ok(())
    }
}

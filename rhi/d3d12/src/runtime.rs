use crate::{
    IN_FLIGHT, Options,
    platform::Platform,
    queue::{Lifetime, Queue},
    resource::{allocate, transition},
    transfer::{self, Readback},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

pub struct Runtime {
    inner: Lifetime<[Option<TestFrame>; IN_FLIGHT]>,
}

struct TestFrame {
    _target: ID3D12Resource,
    _rtv: Option<ID3D12DescriptorHeap>,
    readback: Readback,
    expected: Vec<u8>,
    label: &'static str,
}

struct TestCase {
    label: &'static str,
    format: DXGI_FORMAT,
    shape: [u32; 3],
    mips: u16,
    volume: bool,
    clear: bool,
}

fn cases() -> [TestCase; 6] {
    [
        TestCase {
            label: "clear",
            format: DXGI_FORMAT_R8G8B8A8_UNORM,
            shape: [417, 239, 1],
            mips: 1,
            volume: false,
            clear: true,
        },
        TestCase {
            label: "surface",
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            shape: [911, 513, 1],
            mips: 1,
            volume: false,
            clear: false,
        },
        TestCase {
            label: "wind",
            format: DXGI_FORMAT_R8G8B8A8_SNORM,
            shape: [32, 8, 32],
            mips: 1,
            volume: true,
            clear: false,
        },
        TestCase {
            label: "colour",
            format: DXGI_FORMAT_BC3_UNORM_SRGB,
            shape: [2048, 2048, 1],
            mips: 10,
            volume: false,
            clear: false,
        },
        TestCase {
            label: "normals",
            format: DXGI_FORMAT_BC5_UNORM,
            shape: [64, 64, 2],
            mips: 7,
            volume: false,
            clear: false,
        },
        TestCase {
            label: "hdr",
            format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            shape: [127, 129, 1],
            mips: 1,
            volume: false,
            clear: false,
        },
    ]
}
impl TestCase {
    fn bytes(&self, index: usize) -> Vec<u8> {
        let [w, h, d] = self.shape;
        if self.clear {
            return [255, 0, 255, 255].repeat((w * h) as usize);
        }
        let bytes: u32 = (0..self.mips)
            .map(|i| {
                let w = (w >> i).max(1);
                let h = (h >> i).max(1);
                match self.format {
                    DXGI_FORMAT_BC3_UNORM_SRGB | DXGI_FORMAT_BC5_UNORM => {
                        w.div_ceil(4) * h.div_ceil(4) * 16
                    }
                    DXGI_FORMAT_R16G16B16A16_FLOAT => w * h * 8,
                    _ => w * h * 4,
                }
            })
            .sum::<u32>()
            * d;
        (0..bytes)
            .map(|i| {
                i.wrapping_mul(0x9e3779b9)
                    .rotate_right(13)
                    .wrapping_add(index as u32) as u8
            })
            .collect()
    }
}

impl Runtime {
    /// Open before any other graphics API if validation is requested.
    pub fn open(options: Options) -> Result<Self> {
        let platform = Platform::open(options)?;
        let queue = Queue::new(&platform.device)?;
        Ok(Self {
            inner: Lifetime {
                platform,
                queue: ManuallyDrop::new(queue),
                resources: ManuallyDrop::new(std::array::from_fn(|_| None)),
            },
        })
    }
    #[cfg(feature = "forest")]
    pub fn forest_pipelines(&self) -> Result<Value> {
        crate::forest::validate_pipelines(&self.inner.platform)
    }
    #[cfg(feature = "forest")]
    pub fn forest_shadow(
        &mut self,
        input: &crate::forest::ShadowInput<'_>,
    ) -> Result<crate::forest::ShadowOutput> {
        crate::forest::draw_shadow(&self.inner.platform, input)
    }
    pub fn info(&self) -> Result<Value> {
        // SAFETY: This query reads only the retained factory's generation.
        let current = unsafe { self.inner.platform.factory.IsCurrent().as_bool() };
        Ok(json!({
            "adapter":self.inner.platform.describe()?,
            "factory_current":current,"queue":"direct","frequency_hz":self.inner.queue.frequency,
            "frames_in_flight":IN_FLIGHT
        }))
    }
    fn retire(&mut self, i: usize, results: &mut Vec<Value>) -> Result<()> {
        let Some((number, times)) = self.inner.queue.retire(&self.inner.platform, i)? else {
            return Ok(());
        };
        let frame = self.inner.resources[i]
            .take()
            .context("Missing test frame")?;
        // SAFETY: Queue::retire waited for this slot's copy and rejected the
        // device-removed sentinel. No commands access this private readback now.
        let bytes = unsafe { frame.readback.packed()? };
        ensure!(
            frame.expected == bytes,
            "D3D12 {} transfer mismatch at fence {number}",
            frame.label
        );
        ensure!(times.len() == 2, "Incomplete timing data");
        results.push(
            json!({"case":frame.label,"bytes":bytes.len(),"slot":i,"fence":number,
            "produce_ns":times[0],"download_ns":times[1]}),
        );
        Ok(())
    }
    fn execute(&mut self, index: usize, case: TestCase) -> Result<()> {
        let d = &self.inner.platform.device;
        let [width, height, depth] = case.shape;
        let format = case.format;
        let state = if case.clear {
            D3D12_RESOURCE_STATE_RENDER_TARGET
        } else {
            D3D12_RESOURCE_STATE_COPY_DEST
        };
        let clear = case.clear.then_some(D3D12_CLEAR_VALUE {
            Format: format,
            Anonymous: D3D12_CLEAR_VALUE_0 {
                Color: [1., 0., 1., 1.],
            },
        });
        let target = allocate(
            d,
            D3D12_HEAP_TYPE_DEFAULT,
            &D3D12_RESOURCE_DESC {
                Dimension: if case.volume {
                    D3D12_RESOURCE_DIMENSION_TEXTURE3D
                } else {
                    D3D12_RESOURCE_DIMENSION_TEXTURE2D
                },
                Width: width.into(),
                Height: height,
                DepthOrArraySize: depth as u16,
                MipLevels: case.mips,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Flags: if case.clear {
                    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
                } else {
                    D3D12_RESOURCE_FLAG_NONE
                },
                ..Default::default()
            },
            state,
            clear.as_ref(),
        )?;
        let count = u32::from(case.mips) * if case.volume { 1 } else { depth };
        let expected = case.bytes(index);
        let i = self.inner.queue.index();
        let slot = self.inner.queue.start()?;
        let list = &slot.list;
        slot.stamps.mark(list);
        let rtv = if case.clear {
            // SAFETY: This compatible non-MSAA 2D target is in RENDER_TARGET.
            // Its RTV heap and resource stay with this frame until retirement.
            unsafe {
                let heap: ID3D12DescriptorHeap =
                    d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                        Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                        NumDescriptors: 1,
                        ..Default::default()
                    })?;
                let handle = heap.GetCPUDescriptorHandleForHeapStart();
                d.CreateRenderTargetView(&target, None, handle);
                list.ClearRenderTargetView(handle, &[1., 0., 1., 1.], None);
                Some(heap)
            }
        } else {
            slot.uploads
                .push(transfer::upload(d, list, &target, 0, count, &expected)?);
            None
        };
        transition(list, &target, state, D3D12_RESOURCE_STATE_COPY_SOURCE);
        slot.stamps.mark(list);
        let readback = transfer::readback(d, list, &target, 0, count)?;
        slot.stamps.mark(list);
        self.inner.resources[i] = Some(TestFrame {
            _target: target,
            _rtv: rtv,
            readback,
            expected,
            label: case.label,
        });
        self.inner.queue.submit()?;
        Ok(())
    }
    /// Exercise packed transfers, frame-slot reuse, fence ordering and timestamps.
    pub fn validate(&mut self) -> Result<Value> {
        let mut results = vec![];
        for (n, case) in cases().into_iter().enumerate() {
            self.retire(self.inner.queue.index(), &mut results)?;
            self.execute(n, case)?;
        }
        for i in 0..IN_FLIGHT {
            self.retire(i, &mut results)?;
        }
        let warnings = self.inner.platform.check_messages()?;
        ensure!(results.len() == cases().len(), "Missing frame results");
        Ok(
            json!({"cases":results,"warnings":warnings,"completed":self.inner.queue.completed(&self.inner.platform)?}),
        )
    }
}

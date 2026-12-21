use super::*;
use graph::*;
use tables::Source;
use trace::{Key, Trace};

type List = ID3D12GraphicsCommandList;
pub(super) struct Attachment {
    pub texture: Texture,
    state: D3D12_RESOURCE_STATES,
}
impl Attachment {
    pub fn set(&mut self, list: &List, state: D3D12_RESOURCE_STATES) {
        transition(list, &self.texture.raw, self.state, state);
        self.state = state;
    }
    pub(super) fn graph_layout(&self) -> Option<Layout> {
        Some(match self.state {
            SAMPLED => Layout::Shader,
            D3D12_RESOURCE_STATE_RENDER_TARGET => Layout::Colour,
            D3D12_RESOURCE_STATE_DEPTH_WRITE => Layout::DepthWrite,
            D3D12_RESOURCE_STATE_COPY_SOURCE => Layout::CopySource,
            D3D12_RESOURCE_STATE_COPY_DEST => Layout::CopyDest,
            D3D12_RESOURCE_STATE_RESOLVE_SOURCE => Layout::ResolveSource,
            D3D12_RESOURCE_STATE_RESOLVE_DEST => Layout::ResolveDest,
            state
                if state
                    == (D3D12_RESOURCE_STATE_DEPTH_READ
                        | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE) =>
            {
                Layout::DepthReadSampled
            }
            _ => return None,
        })
    }

    fn depth(d: &ID3D12Device, size: [u32; 2], layers: u16, samples: u32) -> Result<Self> {
        Ok(Self {
            texture: Texture::depth(d, size, layers, samples)?,
            state: D3D12_RESOURCE_STATE_DEPTH_WRITE,
        })
    }
}

pub(super) struct Colour {
    pub image: Attachment,
    pub rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
}
impl Colour {
    fn new(
        d: &ID3D12Device,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        size: [u32; 2],
        format: DXGI_FORMAT,
        samples: u32,
    ) -> Result<Self> {
        let mut desc = Texture::image(format, size);
        desc.SampleDesc.Count = samples;
        desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let state = D3D12_RESOURCE_STATE_RENDER_TARGET;
        let clear = D3D12_CLEAR_VALUE {
            Format: format,
            Anonymous: D3D12_CLEAR_VALUE_0 {
                Color: [0., 0., 0., 1.],
            },
        };
        let texture = Texture::new(d, desc, state, Some(&clear))?;
        // SAFETY: The RTV inherits the format, extent and sample count of this
        // typed resource. Its slot remains owned until a drained resize.
        unsafe {
            d.CreateRenderTargetView(&texture.raw, None, rtv);
        }
        Ok(Self {
            image: Attachment { texture, state },
            rtv,
        })
    }
    pub fn begin(&mut self, list: &List) {
        self.image.set(list, D3D12_RESOURCE_STATE_RENDER_TARGET);
        // SAFETY: This live RTV belongs to the resource transitioned above.
        unsafe {
            list.ClearRenderTargetView(self.rtv, &[0., 0., 0., 1.], None);
        }
    }
    pub fn sample(&mut self, list: &List) {
        self.image.set(list, SAMPLED);
    }
}

pub(super) const MAIN_DEPTH: u32 = 14;
pub(super) const EMBER_DEPTH: u32 = 15;
pub(super) const MIRROR_DEPTH: u32 = 16;

pub(super) struct TemporalTargets {
    pub colour: [Colour; 2],
    pub motion: Colour,
    pub wind: Attachment,
}

pub(super) struct Targets {
    pub size: [u32; 2],
    pub half: [u32; 2],
    pub shadow_side: u32,
    pub bounce_side: u32,
    pub sun: Attachment,
    pub local: Attachment,
    pub lights_ready: bool,
    pub wind: Attachment,
    pub wind_ready: bool,
    wind_uploads: Vec<transfer::TextureUpload>,
    pub bounce: [Colour; 3],
    pub depth: Attachment,
    pub reflection_depth: Attachment,
    pub reflection: Colour,
    pub msaa: Colour,
    pub hdr: Attachment,
    pub history: Option<TemporalTargets>,
    pub glow: Colour,
    pub film: Colour,
    pub output: Option<Colour>,
    pub sprites: ID3D12Resource,
    pub dsv: Heap,
    _rtv: Heap,
}
impl Targets {
    pub fn new(
        d: &ID3D12Device,
        size: [u32; 2],
        lean: bool,
        offscreen: bool,
        temporal: bool,
    ) -> Result<Self> {
        ensure!(
            size.iter().all(|v| (1..=8192).contains(v)),
            "Unsupported forest output extent"
        );
        let half = size.map(|n| (n / 2).max(1));
        let shadow_side = if lean { 1024 } else { 2048 };
        let bounce_side = if lean { 128 } else { 256 };
        let sun = Attachment::depth(d, [shadow_side; 2], 2, 1)?;
        let local = Attachment::depth(d, [shadow_side / 4; 2], 12, 1)?;
        let depth = Attachment::depth(d, size, 1, MSAA)?;
        let reflection_depth = Attachment::depth(d, half, 1, 1)?;
        let mut field = Texture::image(DXGI_FORMAT_R8G8B8A8_SNORM, [32, 8]);
        field.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        field.DepthOrArraySize = 32;
        let wind = Attachment {
            texture: Texture::new(d, field, D3D12_RESOURCE_STATE_COPY_DEST, None)?,
            state: D3D12_RESOURCE_STATE_COPY_DEST,
        };
        let wind_uploads = (0..IN_FLIGHT)
            .map(|_| transfer::TextureUpload::new(d, &wind.texture.raw, 0, 1, 32 * 8 * 32 * 4))
            .collect::<Result<_>>()?;
        let dsv = Heap::new(d, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 17)?;
        for i in 0..2 {
            sun.texture.dsv(d, dsv.cpu(i), i, false);
        }
        for i in 0..12 {
            local.texture.dsv(d, dsv.cpu(2 + i), i, false);
        }
        depth.texture.dsv(d, dsv.cpu(MAIN_DEPTH), 0, false);
        depth.texture.dsv(d, dsv.cpu(EMBER_DEPTH), 0, true);
        reflection_depth
            .texture
            .dsv(d, dsv.cpu(MIRROR_DEPTH), 0, false);

        let rtv = Heap::new(
            d,
            D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
            if temporal { 11 } else { 8 },
        )?;
        let one = |i, dims| Colour::new(d, rtv.cpu(i), dims, HDR, 1);
        let gi = [bounce_side; 2];
        let bounce = [one(0, gi)?, one(1, gi)?, one(2, gi)?];
        let reflection = one(3, half)?;
        let glow = one(4, half)?;
        let film = one(5, size)?;
        let msaa = Colour::new(d, rtv.cpu(6), size, HDR, MSAA)?;
        let output = offscreen
            .then(|| Colour::new(d, rtv.cpu(7), size, OFFSCREEN, 1))
            .transpose()?;
        let history = if temporal {
            Some(TemporalTargets {
                colour: [one(8, size)?, one(9, size)?],
                motion: Colour::new(d, rtv.cpu(10), size, DXGI_FORMAT_R16G16_FLOAT, MSAA)?,
                wind: Attachment {
                    texture: Texture::new(d, field, D3D12_RESOURCE_STATE_COPY_DEST, None)?,
                    state: D3D12_RESOURCE_STATE_COPY_DEST,
                },
            })
        } else {
            None
        };
        let hdr = Attachment {
            texture: Texture::new(
                d,
                Texture::image(HDR, size),
                D3D12_RESOURCE_STATE_RESOLVE_DEST,
                None,
            )?,
            state: D3D12_RESOURCE_STATE_RESOLVE_DEST,
        };
        let sprites = buffer(
            d,
            MAX_SPRITES as u64 * SPRITE_BYTES,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        )?;
        Ok(Self {
            size,
            half,
            shadow_side,
            bounce_side,
            sun,
            local,
            lights_ready: false,
            wind,
            wind_ready: false,
            wind_uploads,
            bounce,
            depth,
            reflection_depth,
            reflection,
            msaa,
            hdr,
            history,
            glow,
            film,
            output,
            sprites,
            dsv,
            _rtv: rtv,
        })
    }

    fn keep_wind(&mut self, list: &List, trace: Option<&Trace>) {
        if let Some(history) = &mut self.history {
            if let Some(trace) = trace {
                trace.pass("keep_previous_wind");
                trace.access(Source::Wind, Region::Whole, COPY_FROM);
                trace.access(Source::PreviousWind, Region::Whole, COPY_TO);
            }
            let old = &mut history.wind;
            self.wind.set(list, D3D12_RESOURCE_STATE_COPY_SOURCE);
            old.set(list, D3D12_RESOURCE_STATE_COPY_DEST);
            // SAFETY: Both volumes have identical layouts and live on this direct queue.
            unsafe {
                list.CopyResource(&old.texture.raw, &self.wind.texture.raw);
            }
            old.set(list, SAMPLED);
        }
    }

    pub fn inputs(
        &mut self,
        i: usize,
        slot: &Slot,
        wind: Option<&[u8]>,
        trace: Option<&Trace>,
    ) -> Result<()> {
        let list = &slot.list;
        if !self.lights_ready {
            if let Some(trace) = trace {
                trace.pass("initialize_optional_inputs");
                for source in [Source::Reflection, Source::Glow, Source::Bounce(0)] {
                    trace.access(source, Region::Whole, CLEAR_COLOUR);
                }
                if self.history.is_some() {
                    trace.access(Source::HistoryColour(1), Region::Whole, CLEAR_COLOUR);
                }
            }
            // Disabled branches can still have descriptors visible to the pixel shader.
            if let Some(pair) = &mut self.history {
                pair.colour[1].begin(list);
                pair.colour[1].sample(list);
            }
            for target in [&mut self.reflection, &mut self.glow, &mut self.bounce[0]] {
                target.begin(list);
                target.sample(list);
            }
        }
        let first_wind = !self.wind_ready;
        if !first_wind {
            self.keep_wind(list, trace);
        }
        if let Some(data) = wind {
            if let Some(trace) = trace {
                trace.pass("upload_wind");
                trace.transfer_buffer(Key::WindUpload, data.len() as u64, true);
                trace.access(Source::Wind, Region::Whole, COPY_TO);
            }
            self.wind.set(&slot.list, D3D12_RESOURCE_STATE_COPY_DEST);
            // SAFETY: Queue::start has retired slot i. Each slot has its own
            // staging memory and all copies target the same ordered wind field.
            unsafe { self.wind_uploads[i].record(&slot.list, data)? };
            self.wind_ready = true;
        }
        ensure!(self.wind_ready, "Wind volume missing on first frame");
        if first_wind {
            self.keep_wind(list, trace);
        }
        self.wind.set(list, SAMPLED);
        Ok(())
    }
}

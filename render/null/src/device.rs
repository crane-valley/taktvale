use crate::{
    check::Frame,
    loader::{self, Batch, NullLoaded, NullLoader},
    record::NullRecording,
    state::*,
};
use std::sync::{Arc, Mutex, OnceLock};
use taktvale_gpu::*;

#[derive(Clone, Debug)]
pub struct Config {
    pub support: Support,
    pub in_flight: u64,
    /// Keeps what is written into resources and per-draw data in `Pass::sent`.
    pub keep_bytes: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            support: PORTABLE_D32,
            in_flight: 3,
            keep_bytes: false,
        }
    }
}

pub struct NullDevice {
    id: DeviceId,
    in_flight: u64,
    pub(crate) keep_bytes: bool,
    pub(crate) support: Support,
    pub(crate) buffers: Pool<BufferKind, BufferObject>,
    pub(crate) textures: Pool<TextureKind, TextureObject>,
    pub(crate) targets: Pool<TargetKind, TargetObject>,
    pub(crate) layouts: Pool<GroupLayoutKind, LayoutObject>,
    pub(crate) groups: Pool<GroupKind, GroupObject>,
    pub(crate) signatures: Pool<SignatureKind, SignatureObject>,
    pub(crate) pipelines: Pool<PipelineKind, PipelineObject>,
    pub(crate) compute: Pool<ComputePipelineKind, ComputeObject>,
    pub(crate) surfaces: Pool<SurfaceKind, SurfaceObject>,
    pub(crate) readbacks: Mutex<Pool<ReadbackKind, (Submission, usize)>>,
    pub(crate) states: States,
    pub(crate) lost: Arc<OnceLock<String>>,
    pub(crate) recordings: u64,
    pub(crate) submitted: Submission,
    done: Submission,
    retired: Vec<(Submission, u64)>,
    heaps: Vec<(usize, u64)>,
    bytes: u64,
    sealed: bool,
    created: Created,
    reported: Created,
    pub(crate) times: Vec<Timings>,
    pub(crate) frames: Vec<Frame>,
}

impl NullDevice {
    pub fn new(config: Config) -> Result<Self> {
        config.support.check()?;
        let id = DeviceId::next();
        Ok(Self {
            id,
            in_flight: config.in_flight.max(1),
            keep_bytes: config.keep_bytes,
            support: config.support,
            buffers: Pool::new(id),
            textures: Pool::new(id),
            targets: Pool::new(id),
            layouts: Pool::new(id),
            groups: Pool::new(id),
            signatures: Pool::new(id),
            pipelines: Pool::new(id),
            compute: Pool::new(id),
            surfaces: Pool::new(id),
            readbacks: Mutex::new(Pool::new(id)),
            states: States::default(),
            lost: Arc::default(),
            recordings: 0,
            submitted: Submission(0),
            done: Submission(0),
            retired: vec![],
            heaps: vec![],
            bytes: 0,
            sealed: false,
            created: Created::default(),
            reported: Created::default(),
            times: vec![],
            frames: vec![],
        })
    }
    pub fn create_surface(&mut self, format: Format, size: [u32; 2]) -> Result<Surface> {
        self.alive()?;
        if !self.support.formats.allows(format, FormatUse::COLOR) {
            return Err(Error::unsupported(format!("{format:?} as a surface")));
        }
        Ok(self.surfaces.insert(SurfaceObject {
            info: SurfaceInfo {
                format,
                size,
                turn: Turn::None,
                chain: 0,
            },
            turn: Turn::None,
            hidden: false,
            state: Acquired::Ready,
        }))
    }
    pub fn turn_display(&mut self, surface: Surface, turn: Turn) -> Result<()> {
        let s = self.surfaces.get_mut(surface)?;
        s.turn = turn;
        s.state = Acquired::Resize;
        Ok(())
    }
    pub fn set_surface(&mut self, surface: Surface, state: Acquired) -> Result<()> {
        self.surfaces.get_mut(surface)?.state = state;
        Ok(())
    }
    pub fn lose(&mut self, why: &str) {
        let _ = self.lost.set(why.to_owned());
    }
    pub fn take_frames(&mut self) -> Vec<Frame> {
        std::mem::take(&mut self.frames)
    }
    pub fn bytes(&self) -> u64 {
        self.bytes + self.retired.iter().map(|r| r.1).sum::<u64>()
    }
    pub(crate) fn alive(&self) -> Result<()> {
        loader::alive(&self.lost)
    }
    pub(crate) fn finish(&mut self, until: Submission) {
        self.done = self.done.max(until);
        let done = self.done;
        self.retired.retain(|r| r.0 > done);
    }
    pub(crate) fn take_created(&mut self) -> Created {
        let (now, last) = (
            self.created,
            std::mem::replace(&mut self.reported, self.created),
        );
        Created {
            buffers: now.buffers - last.buffers,
            textures: now.textures - last.textures,
            layouts: now.layouts - last.layouts,
            signatures: now.signatures - last.signatures,
            groups: now.groups - last.groups,
            targets: now.targets - last.targets,
            pipelines: now.pipelines - last.pipelines,
            late_pipelines: now.late_pipelines - last.late_pipelines,
        }
    }
    fn retire(&mut self, bytes: u64) {
        self.bytes -= bytes;
        self.retired.push((Submission(self.submitted.0 + 1), bytes))
    }
    fn add_texture(&mut self, object: TextureObject, access: Access, defined: bool) -> Texture {
        self.created.textures += 1;
        let parts = vec![
            Part {
                access,
                defined,
                written: false
            };
            object.parts_all()
        ];
        let texture = self.textures.insert(object);
        self.states.textures.insert(texture, parts);
        texture
    }
    fn add_buffer(
        &mut self,
        object: BufferObject,
        words: Option<Vec<u32>>,
        access: Access,
        defined: bool,
    ) -> Buffer {
        self.created.buffers += 1;
        self.bytes += object.size;
        let indirect = object.uses.contains(BufferUse::INDIRECT);
        let buffer = self.buffers.insert(object);
        self.states.buffers.insert(
            buffer,
            Part {
                access,
                defined,
                written: false,
            },
        );
        if indirect {
            self.states.indirect.insert(buffer, words);
        }
        buffer
    }
    fn signature_slots(&self, signature: Signature) -> Result<(Vec<Slot>, DrawData)> {
        let s = self.signatures.get(signature)?;
        let mut slots = vec![];
        for layout in s.groups.iter().flatten() {
            slots.extend(self.layouts.get(*layout)?.slots.iter().copied())
        }
        Ok((slots, s.data))
    }
    pub(crate) fn color(&self, view: ColorView) -> Result<(Format, [u32; 2], u32)> {
        match view {
            ColorView::Texture {
                texture,
                mip,
                layer,
            } => {
                let t = self.textures.get(texture)?;
                t.holds((mip, 1), (layer, 1))?;
                Ok((t.format, t.desc().mip_size(mip), t.samples))
            }
            ColorView::Surface(surface) => {
                let s = self.surfaces.get(surface)?.info;
                Ok((s.format, s.size, 1))
            }
        }
    }
    pub(crate) fn target_size(&self, target: &TargetObject) -> Result<[u32; 2]> {
        if let Some(view) = target.colors.first() {
            return Ok(self.color(*view)?.1);
        }
        let depth = target
            .depth
            .ok_or_else(|| Error::invalid("a target needs an attachment"))?;
        Ok(self.textures.get(depth.texture)?.size)
    }
    fn target_samples(&self, desc: &TargetDesc) -> Result<u32> {
        match (desc.colors.first(), desc.depth) {
            (Some(view), _) => Ok(self.color(*view)?.2),
            (None, Some(view)) => Ok(self.textures.get(view.texture)?.samples),
            (None, None) => Err(Error::invalid("a target needs an attachment")),
        }
    }
    fn check_attachment(
        &self,
        target: &TargetObject,
        view: ColorView,
        samples: u32,
    ) -> Result<Format> {
        let (format, size, has) = self.color(view)?;
        let want = self.target_size(target)?;
        if (size, has) != (want, samples) {
            return Err(Error::invalid(format!(
                "a colour is {size:?} x{has}, the target {want:?} x{samples}"
            )));
        }
        if let ColorView::Texture { texture, .. } = view {
            let t = self.textures.get(texture)?;
            if !t.uses.contains(TextureUse::COLOR) {
                return Err(Error::invalid(format!(
                    "{} was not made for colour output",
                    t.name
                )));
            }
        }
        Ok(format)
    }
    fn check_target(&self, target: &TargetObject) -> Result<()> {
        let size = self.target_size(target)?;
        let formats: Vec<Format> = target
            .colors
            .iter()
            .map(|v| self.check_attachment(target, *v, target.samples))
            .collect::<Result<_>>()?;
        if !target.resolves.is_empty() && target.resolves.len() != formats.len() {
            return Err(Error::invalid(
                "resolves are named for every colour or for none",
            ));
        }
        for (view, source) in target.resolves.iter().zip(&formats) {
            let Some(view) = view else { continue };
            if matches!(view, ColorView::Surface(_)) {
                return Err(Error::invalid("a surface is only drawn into"));
            }
            let format = self.check_attachment(target, *view, 1)?;
            if target.samples == 1 || format != *source {
                return Err(Error::invalid(format!(
                    "{source:?} x{} does not resolve into {format:?}",
                    target.samples
                )));
            }
            if !self.support.formats.allows(format, FormatUse::RESOLVE) {
                return Err(Error::unsupported(format!("{format:?} resolved")));
            }
        }
        if let Some(view) = target.depth {
            let t = self.textures.get(view.texture)?;
            t.holds((0, 1), (view.layer, 1))?;
            if !t.uses.contains(TextureUse::DEPTH) || (t.size, t.samples) != (size, target.samples)
            {
                return Err(Error::invalid(format!(
                    "{} is no depth attachment of {size:?} x{}",
                    t.name, target.samples
                )));
            }
        }
        for texture in target.inputs.iter().flatten() {
            let t = self.textures.get(*texture)?;
            if !t.uses.contains(TextureUse::PIXEL_INPUT) || t.size != size || target.samples != 1 {
                return Err(Error::invalid(format!(
                    "{} is no pixel input of {size:?} x{}",
                    t.name, target.samples
                )));
            }
        }
        Ok(())
    }
    fn check_bound(&self, slot: &Slot, resource: &Resource) -> Result<()> {
        let mismatch = || Error::invalid(format!("{:?} does not take {resource:?}", slot.binding));
        let l = &self.support.limits;
        let range =
            |r: &BufferRange, uses: BufferUse, align: u32, max: u64, limit: &'static str| {
                let b = self.buffers.get(r.buffer)?;
                if !b.uses.contains(uses) {
                    return Err(Error::invalid(format!(
                        "{} was not made for {uses:?}",
                        b.name
                    )));
                }
                if !r.offset.is_multiple_of(align as u64) {
                    return Err(Error::invalid(format!(
                        "{} is bound at {}, not at a multiple of {align}",
                        b.name, r.offset
                    )));
                }
                if r.size == 0 || r.offset + r.size > b.size {
                    return Err(Error::invalid(format!(
                        "{} holds {} bytes, asked for {r:?}",
                        b.name, b.size
                    )));
                }
                within(limit, r.size, max)
            };
        match (slot.binding, resource) {
            (Binding::Constant { size }, Resource::Constant(r)) => {
                if r.size < size as u64 {
                    return Err(Error::invalid(format!(
                        "the shader reads {size} bytes, the range has {}",
                        r.size
                    )));
                }
                range(
                    r,
                    BufferUse::CONSTANT,
                    l.constant_align,
                    l.constant_range as u64,
                    "constant_range",
                )
            }
            (Binding::Storage { stride }, Resource::Storage(r)) => {
                if [r.offset, r.size].iter().any(|n| n % stride as u64 != 0) {
                    return Err(Error::invalid(format!(
                        "{} bytes at {} are no whole number of {stride} byte elements",
                        r.size, r.offset
                    )));
                }
                range(
                    r,
                    BufferUse::STORAGE,
                    l.storage_align,
                    l.storage_range,
                    "storage_range",
                )
            }
            (Binding::StorageWrite { stride }, Resource::StorageWrite(r)) => {
                if [r.offset, r.size].iter().any(|n| n % stride as u64 != 0) {
                    return Err(Error::invalid(format!(
                        "{} bytes at {} are no whole number of {stride} byte elements",
                        r.size, r.offset
                    )));
                }
                range(
                    r,
                    BufferUse::STORAGE_WRITE,
                    l.storage_align,
                    l.storage_range,
                    "storage_range",
                )
            }
            (Binding::Sampled { dimension, sample }, Resource::Texture(view)) => {
                let t = self.textures.get(view.texture)?;
                t.holds(view.mips, view.layers)?;
                if !t.uses.contains(TextureUse::SAMPLED) || view.dimension != dimension {
                    return Err(mismatch());
                }
                if !view.fits(t.shape) {
                    return Err(Error::invalid(format!(
                        "{} is {:?}, seen as {view:?}",
                        t.name, t.shape
                    )));
                }
                self.check_sample(t, sample)
            }
            (
                Binding::TextureWrite {
                    dimension, format, ..
                },
                Resource::TextureWrite(view),
            ) => {
                let t = self.textures.get(view.texture)?;
                t.holds(view.mips, view.layers)?;
                if !t.uses.contains(TextureUse::STORAGE_WRITE)
                    || (view.dimension, t.format) != (dimension, format)
                {
                    return Err(mismatch());
                }
                if view.mips.1 != 1 || !view.fits(t.shape) {
                    return Err(Error::invalid(format!(
                        "{} is {:?}, a shader writes one mip of it and not {view:?}",
                        t.name, t.shape
                    )));
                }
                Ok(())
            }
            (Binding::PixelInput { sample, .. }, Resource::Texture(view)) => {
                let t = self.textures.get(view.texture)?;
                if !t.uses.contains(TextureUse::PIXEL_INPUT)
                    || *view != TextureView::plain(view.texture)
                {
                    return Err(mismatch());
                }
                if sample == Sample::Filtered {
                    return Err(Error::invalid("a pixel input has no filter"));
                }
                self.check_sample(t, sample)
            }
            _ => Err(mismatch()),
        }
    }
    fn check_sample(&self, t: &TextureObject, sample: Sample) -> Result<()> {
        let fits = match sample {
            Sample::Filtered => {
                t.format.class() == FormatClass::Float
                    && self.support.formats.allows(t.format, FormatUse::LINEAR)
            }
            Sample::Float => t.format.class() == FormatClass::Float,
            Sample::Depth => t.format.is_depth(),
            Sample::Uint => t.format.class() == FormatClass::Uint,
            Sample::Sint => t.format.class() == FormatClass::Sint,
        };
        if fits {
            Ok(())
        } else {
            Err(Error::unsupported(format!(
                "{} ({:?}) read as {sample:?}",
                t.name, t.format
            )))
        }
    }
}

impl Device for NullDevice {
    type Recording<'a> = NullRecording<'a>;
    type Loader = NullLoader;
    type Loaded = NullLoaded;

    fn id(&self) -> DeviceId {
        self.id
    }
    fn support(&self) -> &Support {
        &self.support
    }
    fn create_buffer(&mut self, desc: &BufferDesc) -> Result<Buffer> {
        self.alive()?;
        loader::check_buffer(desc)?;
        let object = BufferObject {
            name: desc.name.to_owned(),
            size: desc.size,
            uses: desc.uses,
        };
        Ok(self.add_buffer(object, loader::blank_words(desc), Access::NONE, false))
    }
    fn create_texture(&mut self, desc: &TextureDesc) -> Result<Texture> {
        self.alive()?;
        desc.check(&self.support)?;
        self.bytes += desc.bytes();
        Ok(self.add_texture(TextureObject::new(desc), Access::NONE, false))
    }
    fn create_transients(&mut self, descs: &[TransientDesc]) -> Result<Vec<Transient>> {
        self.alive()?;
        let mut items = vec![];
        for d in descs {
            d.texture.check(&self.support)?;
            if (d.texture.mips, d.texture.layers, d.texture.shape) != (1, 1, Shape::Flat)
                || d.span.0 > d.span.1
            {
                return Err(Error::invalid(format!(
                    "{}: a transient has one mip, one layer and a span",
                    d.texture.name
                )));
            }
            let size = if d.on_tile {
                0
            } else {
                d.texture.bytes().next_multiple_of(65536)
            };
            items.push(Footprint {
                size,
                align: 65536,
                class: u32::from(d.on_tile),
                span: d.span,
            });
        }
        let placed = place(&items);
        let bytes = placed.sizes.iter().map(|s| s.1).sum();
        self.bytes += bytes;
        self.heaps.push((descs.len(), bytes));
        let heap = Some(self.heaps.len() - 1);
        let object = |d: &TransientDesc| TextureObject {
            on_tile: d.on_tile,
            heap,
            ..TextureObject::new(&d.texture)
        };
        let made: Vec<Texture> = descs
            .iter()
            .map(|d| self.add_texture(object(d), Access::NONE, false))
            .collect();
        for (texture, shares) in made.iter().zip(&placed.shares) {
            self.textures.get_mut(*texture)?.shares = shares.iter().map(|&i| made[i]).collect();
            self.states.alive.insert(*texture, false);
        }
        Ok(made
            .into_iter()
            .zip(placed.shares)
            .map(|(texture, shares)| Transient { texture, shares })
            .collect())
    }
    fn create_target(&mut self, desc: &TargetDesc) -> Result<Target> {
        self.alive()?;
        let place = |e: Error| e.at(desc.name);
        let l = &self.support.limits;
        within(
            "color_attachments",
            desc.colors.len() as u64,
            l.color_attachments as u64,
        )
        .map_err(place)?;
        within(
            "stage_pixel_inputs",
            desc.inputs.len() as u64,
            l.stage_pixel_inputs as u64,
        )
        .map_err(place)?;
        let mut chains = vec![];
        for view in desc.colors {
            if let ColorView::Surface(s) = view {
                chains.push((*s, self.surfaces.get(*s).map_err(place)?.info.chain))
            }
        }
        let target = TargetObject {
            name: desc.name.to_owned(),
            colors: desc.colors.to_vec(),
            resolves: desc.resolves.to_vec(),
            samples: self.target_samples(desc).map_err(place)?,
            depth: desc.depth,
            inputs: desc.inputs.to_vec(),
            chains,
        };
        self.check_target(&target).map_err(place)?;
        self.created.targets += 1;
        Ok(self.targets.insert(target))
    }
    fn create_group_layout(&mut self, desc: &GroupLayoutDesc) -> Result<GroupLayout> {
        self.alive()?;
        desc.check(&self.support)?;
        self.created.layouts += 1;
        Ok(self.layouts.insert(LayoutObject {
            name: desc.name.to_owned(),
            slots: desc.slots.to_vec(),
        }))
    }
    fn create_group(&mut self, desc: &GroupDesc) -> Result<Group> {
        self.alive()?;
        let place = |e: Error| e.at(desc.name);
        let layout = self.layouts.get(desc.layout).map_err(place)?;
        let mut bound = vec![];
        for slot in layout
            .slots
            .iter()
            .filter(|s| s.binding.class() != Class::S)
        {
            let fits = |b: &&Bound| {
                (b.register, b.resource.class()) == (slot.register, slot.binding.class())
            };
            let mut found = desc.bound.iter().filter(fits);
            let (Some(b), None) = (found.next(), found.next()) else {
                return Err(place(Error::invalid(format!(
                    "{:?}{} of {} needs exactly one resource",
                    slot.binding.class(),
                    slot.register,
                    layout.name
                ))));
            };
            self.check_bound(slot, &b.resource).map_err(|e| {
                place(e.at(&format!("{:?}{}", slot.binding.class(), slot.register)))
            })?;
            bound.push((*slot, b.resource));
        }
        if bound.len() != desc.bound.len() {
            return Err(place(Error::invalid(format!(
                "{} has no slot for one of the resources",
                layout.name
            ))));
        }
        self.created.groups += 1;
        Ok(self.groups.insert(GroupObject {
            name: desc.name.to_owned(),
            layout: desc.layout,
            bound,
        }))
    }
    fn create_signature(&mut self, desc: &SignatureDesc) -> Result<Signature> {
        self.alive()?;
        within(
            "groups",
            GROUPS as u64 + 1,
            self.support.limits.groups as u64,
        )?;
        desc.data
            .check(&self.support)
            .map_err(|e| e.at(desc.name))?;
        for layout in desc.groups.iter().flatten() {
            self.layouts.get(*layout).map_err(|e| e.at(desc.name))?;
        }
        self.created.signatures += 1;
        Ok(self.signatures.insert(SignatureObject {
            groups: desc.groups,
            data: desc.data,
        }))
    }
    fn create_pipelines(&mut self, descs: &[PipelineDesc]) -> Result<Vec<Pipeline>> {
        self.alive()?;
        let mut made = vec![];
        for desc in descs {
            if self.sealed {
                late_pipeline(desc.name, &mut self.created)?
            }
            let (slots, data) = self
                .signature_slots(desc.signature)
                .map_err(|e| e.at(desc.name))?;
            desc.check(slots.iter(), data, &self.support)?;
            self.created.pipelines += 1;
            made.push(
                self.pipelines.insert(PipelineObject {
                    name: desc.name.to_owned(),
                    signature: desc.signature,
                    streams: desc
                        .streams
                        .iter()
                        .map(|s| StreamObject {
                            stride: s.stride,
                            rate: s.rate,
                        })
                        .collect(),
                    outputs: desc.outputs.clone(),
                    depth: desc.depth,
                }),
            )
        }
        Ok(made)
    }
    fn create_compute_pipelines(
        &mut self,
        descs: &[ComputePipelineDesc],
    ) -> Result<Vec<ComputePipeline>> {
        self.alive()?;
        let mut made = vec![];
        for desc in descs {
            if self.sealed {
                late_pipeline(desc.name, &mut self.created)?
            }
            let (slots, data) = self
                .signature_slots(desc.signature)
                .map_err(|e| e.at(desc.name))?;
            desc.check(slots.iter(), data, &self.support)?;
            self.created.pipelines += 1;
            made.push(self.compute.insert(ComputeObject {
                name: desc.name.to_owned(),
                signature: desc.signature,
            }))
        }
        Ok(made)
    }
    fn destroy_buffer(&mut self, buffer: Buffer) -> Result<()> {
        let b = self.buffers.remove(buffer)?;
        self.states.buffers.remove(&buffer);
        self.states.indirect.remove(&buffer);
        self.retire(b.size);
        Ok(())
    }
    fn destroy_texture(&mut self, texture: Texture) -> Result<()> {
        let t = self.textures.remove(texture)?;
        self.states.textures.remove(&texture);
        self.states.alive.remove(&texture);
        match t.heap {
            Some(heap) => {
                self.heaps[heap].0 -= 1;
                if self.heaps[heap].0 == 0 {
                    self.retire(self.heaps[heap].1)
                }
            }
            None => self.retire(t.desc().bytes()),
        }
        Ok(())
    }
    fn destroy_target(&mut self, target: Target) -> Result<()> {
        self.targets.remove(target).map(|_| ())
    }
    fn destroy_group(&mut self, group: Group) -> Result<()> {
        self.groups.remove(group).map(|_| ())
    }
    fn loader(&self) -> Result<NullLoader> {
        self.alive()?;
        let (support, lost) = (self.support.clone(), self.lost.clone());
        Ok(NullLoader {
            device: self.id,
            support,
            lost,
            batch: Batch::default(),
        })
    }
    fn ready(&self, _: &NullLoaded) -> Result<bool> {
        self.alive().map(|_| true)
    }
    fn adopt(&mut self, loaded: NullLoaded) -> Result<Adopted> {
        self.alive()?;
        if loaded.device != self.id {
            return Err(Error::Stale("a batch of another device".into()));
        }
        let mut made = Adopted::default();
        for b in loaded.batch.buffers {
            made.buffers
                .push(self.add_buffer(b.object, b.words, b.after, true))
        }
        for t in loaded.batch.textures {
            self.bytes += t.object.desc().bytes();
            let blank = t.blank();
            let texture = self.add_texture(t.object, t.after, true);
            let object = self.textures.get(texture)?;
            let parts = self.states.textures.get_mut(&texture).unwrap();
            for mip in blank {
                for layer in 0..object.layers {
                    parts[object.part(mip, layer)] = Part::NEW
                }
            }
            made.textures.push(texture)
        }
        Ok(made)
    }
    fn seal(&mut self) {
        self.sealed = true
    }
    fn created(&self) -> Created {
        self.created
    }
    fn surface(&self, surface: Surface) -> Result<SurfaceInfo> {
        Ok(self.surfaces.get(surface)?.info)
    }
    fn resize_surface(&mut self, surface: Surface, size: [u32; 2]) -> Result<()> {
        self.alive()?;
        let side = size[0].max(size[1]);
        within(
            "texture_side",
            side as u64,
            self.support.limits.texture_side as u64,
        )?;
        let s = self.surfaces.get_mut(surface)?;
        s.hidden = size.contains(&0);
        let size = s.turn.size(size);
        let fits = (s.info.size, s.info.turn) == (size, s.turn) && s.state != Acquired::Resize;
        if s.hidden || fits {
            return Ok(());
        }
        s.info = SurfaceInfo {
            size,
            turn: s.turn,
            chain: s.info.chain + 1,
            ..s.info
        };
        if s.state == Acquired::Resize {
            s.state = Acquired::Ready
        }
        Ok(())
    }
    fn destroy_surface(&mut self, surface: Surface) -> Result<()> {
        self.wait_idle()?;
        self.surfaces.remove(surface).map(|_| ())
    }
    fn record(&mut self) -> Result<NullRecording<'_>> {
        self.alive()?;
        self.finish(Submission(
            (self.submitted.0 + 1).saturating_sub(self.in_flight),
        ));
        Ok(NullRecording::new(self))
    }
    fn wait(&mut self, submission: Submission) -> Result<()> {
        self.alive()?;
        if submission > self.submitted {
            return Err(Error::invalid(format!(
                "{submission:?} was never submitted"
            )));
        }
        self.finish(submission);
        Ok(())
    }
    fn done(&mut self) -> Result<Submission> {
        self.alive()?;
        Ok(self.done)
    }
    fn wait_idle(&mut self) -> Result<()> {
        self.wait(self.submitted)
    }
    fn read(&mut self, readback: Readback) -> Result<Option<Vec<u8>>> {
        self.alive()?;
        let pool = self.readbacks.get_mut().unwrap_or_else(|e| e.into_inner());
        if pool.get(readback)?.0 > self.done {
            return Ok(None);
        }
        Ok(Some(vec![0; pool.remove(readback)?.1]))
    }
    fn timings(&mut self) -> Result<Option<Timings>> {
        self.alive()?;
        let ready = self
            .times
            .first()
            .is_some_and(|t| t.submission <= self.done);
        Ok(ready.then(|| self.times.remove(0)))
    }
}

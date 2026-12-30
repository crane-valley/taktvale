//! Native stage for a resident world, moving actors and a pixel-space overlay.
//! Triangle lists use 10 little-endian floats per vertex. Ordinary geometry has
//! position, normal, RGB and material (opacity for overlays). [Textured]
//! draws use the last four floats for UV and two zeros.
//!
//! Before building on Windows x64, set `TAKTVALE_DXC` to the absolute path
//! to the x64 Windows SDK `dxc.exe`. The default hardware adapter does not
//! fall back to software. Select [crate::Adapter::Warp] for software rendering.
use crate::{
    IN_FLIGHT, Options, Presentation,
    objects::{self, Heap, Texture},
    platform::Platform,
    queue::{Lifetime, Queue, Slot},
    resource::transition,
    surface::{OUTPUT, Surface},
    transfer::{self, Readback},
};
use anyhow::{Context, Result, ensure};
pub use raw_window_handle::HasWindowHandle;
use serde_json::Value;
use std::{
    mem::ManuallyDrop,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

mod lamp;
#[cfg(test)]
mod lifetime;
mod pipeline;
mod rig;
pub use crate::platform::DeviceCalls;
pub use rig::Pose;
mod settlement;
pub use settlement::{PointLight, SettlementView, WindField};
mod sampling;
use sampling::Multisample;
pub use sampling::Sampling;
#[cfg(test)]
mod tests;
mod textured;
mod upload;
pub use textured::{BaseColor, Textured};

use lamp::Lamp;
use pipeline::Pipeline;
use upload::{Bindings, Upload};

include!(concat!(env!("OUT_DIR"), "/stage_dxil.rs"));

const PHOTO: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
const STRIDE: u32 = 40;

/// Projection rows map local positions into D3D clip space. The orthographic
/// shadow projection omits its constant w row. Colours are linear RGB.
#[derive(Clone, Copy, Debug)]
pub struct Lighting {
    pub clip: [[f32; 4]; 4],
    pub shadow: [[f32; 4]; 3],
    pub eye: [f32; 3],
    pub seconds: f32,
    pub toward_sun: [f32; 3],
    pub normal_bias: f32,
    pub sunlight: [f32; 3],
    pub depth_bias: f32,
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub mist: [f32; 3],
    pub fog_density: f32,
    pub lamp: [f32; 3],
    pub lamp_radius: f32,
    pub emission: [f32; 3],
}

impl Lighting {
    fn pack(
        &self,
        [w, h]: [u32; 2],
        shadow: u32,
        lamp_side: u32,
        shading: Shading,
    ) -> Result<[u8; 256]> {
        let vector = |[x, y, z]: [f32; 3], v| [x, y, z, v];
        let sun_length = self.toward_sun.iter().map(|v| v * v).sum::<f32>();
        ensure!(
            (sun_length - 1.).abs() < 0.01,
            "Stage sun must be a unit direction"
        );
        ensure!(
            self.fog_density >= 0. && self.normal_bias >= 0. && self.depth_bias >= 0.,
            "Invalid stage fog or shadow bias"
        );
        let attenuation = if self.emission == [0.; 3] {
            0.
        } else {
            ensure!(
                self.lamp_radius.is_finite() && self.lamp_radius > 0.,
                "Invalid active lamp radius"
            );
            let falloff = self.lamp_radius.recip().powi(2);
            ensure!(
                falloff.is_normal(),
                "Lamp falloff is outside the supported range"
            );
            falloff
        };
        let lamp_width = if lamp_side == 0 || attenuation == 0. {
            0.
        } else {
            1. / lamp_side as f32
        };
        let [east, south] = shading.phase();
        let rows = [
            self.clip[0],
            self.clip[1],
            self.clip[2],
            self.clip[3],
            self.shadow[0],
            self.shadow[1],
            self.shadow[2],
            vector(self.eye, self.seconds),
            vector(self.toward_sun, self.normal_bias),
            vector(self.sunlight, self.depth_bias),
            vector(self.sky, east),
            vector(self.ground, south),
            vector(self.mist, self.fog_density),
            vector(self.lamp, attenuation),
            vector(self.emission, lamp_width),
            [
                w as f32,
                h as f32,
                shadow as f32,
                if lamp_width > 0. {
                    self.lamp_radius
                } else {
                    0.
                },
            ],
        ];
        let mut bytes = [0; 256];
        for (value, dst) in rows.into_iter().flatten().zip(bytes.as_chunks_mut::<4>().0) {
            ensure!(value.is_finite(), "Non-finite stage uniform");
            dst.copy_from_slice(&value.to_le_bytes());
        }
        Ok(bytes)
    }
}

pub struct Frame<'a> {
    pub light: Lighting,
    pub actors: &'a [u8],
    /// Pixel-space triangles with linear RGB and straight opacity.
    /// Build them with `taktvale_view::overlay` or supply the vertex bytes directly.
    pub overlay: &'a [u8],
}

/// Optional world-space particles are sampled after opaque geometry and before the HUD.
/// Supply back-to-front triangles on a painted stage. Each 40-byte vertex stores
/// position, signed quad coordinates and noise phase, linear RGB and opacity.
#[derive(Clone, Copy, Default)]
pub struct Layers<'a> {
    pub pose: Pose<'a>,
    pub particles: &'a [u8],
}

impl<'a> From<Pose<'a>> for Layers<'a> {
    fn from(pose: Pose<'a>) -> Self {
        Self {
            pose,
            particles: &[],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    #[default]
    Linear,
    Painted,
    /// A resident landscape with replaceable buildings and a follow camera.
    Settlement,
    /// Integer metre offsets for the district's repeating surface textures.
    Valley {
        origin_m: [i32; 2],
    },
}

impl Shading {
    fn phase(self) -> [f32; 2] {
        match self {
            Self::Valley { origin_m } => origin_m.map(|m| m.rem_euclid(1024) as f32),
            _ => [0.; 2],
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub sampling: Sampling,
    pub shading: Shading,
}

impl From<Sampling> for Settings {
    fn from(sampling: Sampling) -> Self {
        Self {
            sampling,
            ..Self::default()
        }
    }
}

/// Material tags that the caller can rule out for the entire stage, including
/// replacement meshes, actors and rig parts. Use `All` for open-ended content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Materials {
    #[default]
    All,
    /// The background clear is visible wherever geometry ends. No sky triangle (20).
    NoSky,
    /// No meadow (40) or flowing trail water (41). Ordinary water (2) is available.
    NoTrail,
}

pub struct World<'a> {
    pub vertices: &'a [u8],
    pub shadow: u32,
    /// Cube face width for the local light. Zero omits the map and its pipeline.
    pub lamp_shadow: u32,
    pub background: [f32; 3],
}

/// Nanoseconds between GPU timestamps. These exclude vertex uploads, readback
/// and presentation. A displayed frame retires asynchronously on slot reuse.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    pub submission: u64,
    pub pose_ns: u64,
    pub shadow_ns: u64,
    pub lamp_ns: u64,
    pub scene_ns: u64,
    pub overlay_ns: u64,
    pub resolve_ns: u64,
}

struct Photo {
    colour: Texture,
    rtv: Heap,
    pending: Option<Readback>,
}

impl Photo {
    fn new(device: &ID3D12Device, size: [u32; 2], [r, g, b]: [f32; 3]) -> Result<Self> {
        ensure!(
            size.into_iter().all(|v| (1..=4096).contains(&v)),
            "Invalid stage capture size"
        );
        let mut target = Texture::image(PHOTO, size);
        target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let colour = Texture::new(
            device,
            target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            Some(&D3D12_CLEAR_VALUE {
                Format: PHOTO,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    Color: [r, g, b, 1.],
                },
            }),
        )?;
        let rtv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1)?;
        // SAFETY: A single sRGB render target uses its native typed view.
        unsafe { device.CreateRenderTargetView(&colour.raw, None, rtv.cpu(0)) };
        Ok(Self {
            colour,
            rtv,
            pending: None,
        })
    }
}

enum Output<'window> {
    Display(Surface<'window>),
    Capture(Photo),
}

struct Targets {
    depth: Texture,
    sampling: Sampling,
    msaa: Option<Multisample>,
    sun: Texture,
    lamp: Option<Lamp>,
    wind: Option<settlement::Wind>,
    dsv: Heap,
    srv: Heap,
    side: u32,
}

impl Targets {
    fn new(
        device: &ID3D12Device,
        size: [u32; 2],
        side: u32,
        lamp_side: u32,
        sampling: Sampling,
        background: [f32; 3],
        settlement: bool,
    ) -> Result<Self> {
        let depth = Texture::depth(device, size, 1, sampling.count())?;
        let msaa = Multisample::new(device, size, sampling, background)?;
        let sun = Texture::depth(device, [side; 2], 1, 1)?;
        let lamp = (lamp_side > 0)
            .then(|| Lamp::new(device, lamp_side))
            .transpose()?;
        let dsv = Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 2)?;
        let srv = Heap::new(
            device,
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            if settlement {
                5
            } else {
                3 + u32::from(msaa.is_some())
            },
        )?;
        let wind = settlement
            .then(|| settlement::Wind::new(device))
            .transpose()?;
        if let Some(field) = &wind {
            field.texture.srv(device, srv.cpu(4), false);
        }
        if let Some(target) = &msaa {
            target.colour.srv(device, srv.cpu(3), false);
        }
        depth.dsv(device, dsv.cpu(0), 0, false);
        sun.dsv(device, dsv.cpu(1), 0, false);
        sun.srv(device, srv.cpu(0), false);
        lamp::bind(device, srv.cpu(1), None);
        lamp::bind(device, srv.cpu(2), lamp.as_ref());
        Ok(Self {
            depth,
            msaa,
            sampling,
            sun,
            lamp,
            wind,
            dsv,
            srv,
            side,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Landscape,
    Detail,
    Scenery,
}

const TRIANGLE: usize = 3 * STRIDE as usize;
const PAGE: usize = (128 << 20) / TRIANGLE * TRIANGLE;

fn landscape_limit(shading: Shading) -> usize {
    if shading == Shading::Settlement {
        2 * PAGE
    } else {
        PAGE
    }
}

type Resident = (ID3D12Resource, D3D12_VERTEX_BUFFER_VIEW);

fn record_mesh(device: &ID3D12Device, slot: &mut Slot, bytes: &[u8]) -> Result<Resident> {
    Ok(mesh_view(
        objects::mesh_buffer(device, slot, bytes)?,
        bytes.len(),
    ))
}

fn mesh_view(buffer: ID3D12Resource, bytes: usize) -> Resident {
    let view = D3D12_VERTEX_BUFFER_VIEW {
        BufferLocation: objects::address(&buffer),
        SizeInBytes: bytes as u32,
        StrideInBytes: STRIDE,
    };
    (buffer, view)
}

struct Resources<'window> {
    pipeline: Pipeline,
    shading: Shading,
    contacts: Option<[u8; 256]>,
    targets: Targets,
    output: Output<'window>,
    resident: [Option<Resident>; 3],
    uploads: [Upload; IN_FLIGHT],
    rig: Option<rig::Rig>,
    images: Option<textured::Images>,
    posed: [bool; IN_FLIGHT],
    size: [u32; 2],
    background: [f32; 3],
    timings: Option<Timings>,
    usable: bool,
}

/// Wall times for the first direct queue. The owner waits for a worker or
/// spends the whole call on its own thread.
#[derive(Debug)]
pub struct QueueTiming {
    pub worker: bool,
    pub create: Duration,
    pub wait: Duration,
}

type PendingQueue = crate::startup::Worker<(ID3D12CommandQueue, Duration)>;

fn create_direct(device: &ID3D12Device) -> Result<(ID3D12CommandQueue, Duration)> {
    let start = Instant::now();
    let raw = Queue::create_direct(device)?;
    Ok((raw, start.elapsed()))
}

fn prepare_direct(
    device: &ID3D12Device,
    pending: Option<PendingQueue>,
) -> Result<(Queue, QueueTiming)> {
    let (raw, timing) = if let Some(worker) = pending {
        let start = Instant::now();
        let (raw, create) = worker.join()?;
        (
            raw,
            QueueTiming {
                worker: true,
                create,
                wait: start.elapsed(),
            },
        )
    } else {
        let (raw, create) = create_direct(device)?;
        (
            raw,
            QueueTiming {
                worker: false,
                create,
                wait: create,
            },
        )
    };
    Ok((Queue::attach(device, raw)?, timing))
}

struct Opened {
    direct: Option<PendingQueue>,
    hardware: bool,
    platform: Platform,
    started: Instant,
    elapsed: Duration,
    calls: DeviceCalls,
}

impl Opened {
    fn open(options: Options) -> Result<Self> {
        let started = Instant::now();
        let (platform, calls) =
            Platform::open_matching(options, crate::capabilities::require_stage_shaders)?;
        Ok(Self {
            platform,
            started,
            elapsed: started.elapsed(),
            direct: None,
            hardware: options.adapter == crate::Adapter::Hardware,
            calls,
        })
    }
}

/// One speculative hardware open with validation off. Dropping the ticket
/// joins it. The worker never creates a queue or a window.
pub struct DeviceStart(crate::startup::Worker<Opened>);

fn queue_worker(budget: usize) -> bool {
    // The owner can already have a scene compiler and a landscape copy in flight.
    budget >= 4
}

impl DeviceStart {
    pub fn begin() -> Option<Self> {
        if crate::startup_parallelism() < 2 {
            return None;
        }
        crate::startup::Worker::start("stage-device", |_| Opened::open(Options::default()))
            .map(Self)
    }

    /// Finish before creating the window. Propagate failure without restarting selection.
    pub fn finish(self) -> Result<DeviceRequest> {
        let wait = Instant::now();
        let opened = self.0.join()?;
        Ok(DeviceRequest::new(Source::Ready(opened, wait.elapsed())))
    }
}

enum Source {
    Select(Options),
    Ready(Opened, Duration),
}

/// Consume a completed device once or open it during stage construction.
pub struct DeviceRequest {
    source: Source,
    pipeline_cache: bool,
}

impl From<Options> for DeviceRequest {
    fn from(options: Options) -> Self {
        Self::new(Source::Select(options))
    }
}

impl DeviceRequest {
    fn new(source: Source) -> Self {
        Self {
            source,
            pipeline_cache: true,
        }
    }

    /// Skip reads and writes of the application pipeline library for this stage.
    /// Use [Self::window] or [Self::offscreen] to open the stage.
    /// For startup timings, see [ScopedStage::prepare_with_device] and
    /// [ScopedStage::prepare_with_materials].
    /// Other stages, driver caches and the process environment are unaffected.
    #[must_use]
    pub fn without_pipeline_cache(mut self) -> Self {
        self.pipeline_cache = false;
        self
    }

    /// Open a window stage with this request, including any prepared device.
    pub fn window<'window>(
        self,
        window: impl HasWindowHandle + 'window,
        size: [u32; 2],
        scene: World<'_>,
        settings: impl Into<Settings>,
    ) -> Result<ScopedStage<'window>> {
        Ok(ScopedStage::prepare_with_device(
            Some(Box::new(window)),
            size,
            scene,
            self,
            settings.into(),
            true,
        )?
        .0)
    }

    /// Open an offscreen stage with this request.
    pub fn offscreen(
        self,
        size: [u32; 2],
        scene: World<'_>,
        settings: impl Into<Settings>,
    ) -> Result<Stage> {
        Ok(Stage::prepare_with_device(None, size, scene, self, settings.into(), true)?.0)
    }

    /// Start creating the direct queue only after the caller has accepted the
    /// scene. Keep DXGI, fence events and command recording on the owner.
    pub fn start_window_queue(&mut self) {
        if let Source::Ready(opened, _) = &mut self.source
            && opened.direct.is_none()
            && queue_worker(crate::startup::limit())
        {
            let device = opened.platform.device.clone();
            opened.direct =
                crate::startup::Worker::start("stage-queue", move |_| create_direct(&device));
        }
    }

    fn open(self) -> Result<(Opened, bool, Duration)> {
        Ok(match self.source {
            Source::Ready(opened, wait) => (opened, true, wait),
            Source::Select(options) => {
                let opened = Opened::open(options)?;
                let elapsed = opened.elapsed;
                (opened, false, elapsed)
            }
        })
    }

    /// Hold one device across independent offscreen jobs. Each stage still
    /// selects its adapter. D3D12 can return the live singleton for the same
    /// adapter without retaining any stage, queue or scene between jobs.
    /// The hold creates no pipelines and does not pass its cache preference
    /// to other requests. Call [Self::without_pipeline_cache] on each
    /// stage request to skip its pipeline library.
    pub fn with_captures<T>(self, capture: impl FnOnce(DeviceCalls) -> Result<T>) -> Result<T> {
        let (held, _, _) = self.open()?;
        let result = capture(held.calls)?;
        held.platform.healthy()?;
        Ok(result)
    }
}

/// CPU wall times. An early platform open can begin before stage construction.
pub struct Preparation {
    pub early_device: bool,
    pub platform_started: Instant,
    pub platform_wait: Duration,
    pub platform: Duration,
    pub calls: DeviceCalls,
    pub pipelines: Duration,
    /// Main scene graphics PSO construction alone, on either thread.
    pub scene_pipeline: Duration,
    /// From pipeline setup start to the caller's resource preparation.
    /// Includes the scene PSO when using the serial path.
    pub pipeline_owner: Duration,
    pub pipeline_threads: usize,
    pub direct_queue: QueueTiming,
    /// Whether a scoped worker wrote the initial landscape upload.
    pub landscape_worker: bool,
    /// Owner join for a worker, or all pipeline work on the serial path.
    pub pipeline_wait: Duration,
    /// Caller-side queue wait, setup, output, targets and initial mesh recording.
    pub resources: Duration,
}

/// A stage backed by an owned window or an offscreen target.
pub type Stage = ScopedStage<'static>;

/// A stage whose use is bounded by the window owner's lifetime.
/// Normal teardown releases the swap chain before the stored handle. Call
/// `finish` and drop the stage inside the shell callback. Leaking a stage
/// (including a reference cycle) leaks native resources and does not extend
/// a borrowed window's lifetime. A failed GPU drain can also retain resources.
///
/// A borrowed stage can be returned with the lifetime of the window.
///
/// ```
/// use taktvale_d3d12::{Options, stage::{HasWindowHandle, ScopedStage, Stage, World}};
///
/// fn borrow<'w>(window: &'w impl HasWindowHandle, world: World<'_>) -> anyhow::Result<ScopedStage<'w>> {
///     Stage::window(window, [640, 360], world, Options::default())
/// }
/// ```
///
/// It cannot escape as an owned stage.
///
/// ```compile_fail
/// use taktvale_d3d12::{Options, stage::{HasWindowHandle, ScopedStage, Stage, World}};
///
/// fn escape(window: &impl HasWindowHandle, world: World<'_>) -> anyhow::Result<Stage> {
///     Stage::window(window, [640, 360], world, Options::default())
/// }
/// ```
pub struct ScopedStage<'window>(Lifetime<Resources<'window>>);

impl Stage {
    /// Accepts an owned window, a reference or a Taktvale shell window.
    /// Drop a borrowed stage before returning the window to the host.
    pub fn window<'window>(
        window: impl HasWindowHandle + 'window,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
    ) -> Result<ScopedStage<'window>> {
        Self::window_sampled(window, size, scene, options, Sampling::Single)
    }

    pub fn window_sampled<'window>(
        window: impl HasWindowHandle + 'window,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        settings: impl Into<Settings>,
    ) -> Result<ScopedStage<'window>> {
        DeviceRequest::from(options).window(window, size, scene, settings)
    }

    pub fn offscreen(size: [u32; 2], scene: World<'_>, options: Options) -> Result<Self> {
        Self::offscreen_sampled(size, scene, options, Sampling::Single)
    }

    pub fn offscreen_sampled(
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        settings: impl Into<Settings>,
    ) -> Result<Self> {
        DeviceRequest::from(options).offscreen(size, scene, settings)
    }
}

impl<'window> ScopedStage<'window> {
    /// Open the same stage with an optional display and return startup counters.
    /// Hardware with validation off may prepare pipelines and a large landscape on workers.
    pub fn prepare(
        window: Option<Box<dyn HasWindowHandle + 'window>>,
        size: [u32; 2],
        scene: World<'_>,
        options: Options,
        settings: Settings,
        allow_worker: bool,
    ) -> Result<(Self, Preparation)> {
        Self::prepare_with_device(window, size, scene, options.into(), settings, allow_worker)
    }

    /// Consume a one-shot request, including any pending queue for the first window.
    /// `allow_worker` controls additional workers started within this call.
    pub fn prepare_with_device(
        window: Option<Box<dyn HasWindowHandle + 'window>>,
        size: [u32; 2],
        scene: World<'_>,
        request: DeviceRequest,
        settings: Settings,
        allow_worker: bool,
    ) -> Result<(Self, Preparation)> {
        Self::prepare_with_materials(
            window,
            size,
            scene,
            request,
            settings,
            Materials::All,
            allow_worker,
        )
    }

    /// Select a smaller scene shader when the declared material set allows it.
    /// Keep the same declaration when replacing terrain or attaching a rig.
    pub fn prepare_with_materials(
        window: Option<Box<dyn HasWindowHandle + 'window>>,
        size: [u32; 2],
        scene: World<'_>,
        request: DeviceRequest,
        settings: Settings,
        materials: Materials,
        allow_worker: bool,
    ) -> Result<(Self, Preparation)> {
        let Settings { sampling, shading } = settings;
        let World {
            vertices: world,
            shadow,
            lamp_shadow,
            background,
        } = scene;
        ensure!(
            background.iter().all(|v| (0.0..=1.).contains(v)),
            "Invalid stage background"
        );
        ensure!(
            matches!(shadow, 512 | 1024 | 2048),
            "Expected a 512, 1024 or 2048 shadow map"
        );
        ensure!(
            world.len() <= landscape_limit(shading) && world.len().is_multiple_of(TRIANGLE),
            "Invalid world triangle list ({} bytes, limit {})",
            world.len(),
            landscape_limit(shading)
        );
        ensure!(
            matches!(lamp_shadow, 0 | 128 | 256 | 512),
            "Expected 0, 128, 256 or 512 for the lamp shadow"
        );
        let pipeline_cache = request.pipeline_cache;
        let (opening, early_device, platform_wait) = request.open()?;
        let Opened {
            direct,
            hardware,
            platform,
            started,
            elapsed,
            calls,
        } = opening;
        let device = &platform.device;
        sampling.check(device)?;
        let format = if window.is_some() { OUTPUT } else { PHOTO };
        let budget = if allow_worker && hardware && platform.validation == crate::Validation::Off {
            crate::startup::limit()
        } else {
            1
        };
        let program = pipeline::Program::new(settings, lamp_shadow != 0, materials);
        let cache = if hardware && pipeline_cache {
            crate::library::Cache::open(&platform, program.recipe(format))
        } else {
            crate::library::Cache::bypass("disabled")
        };
        let prepare_resources = || -> Result<_> {
            let start = Instant::now();
            let setup = || -> Result<_> {
                let (queue, direct_queue) = prepare_direct(device, direct)?;
                let output = if let Some(window) = window {
                    Output::Display(Surface::new(&platform, &queue, window, size)?)
                } else {
                    Output::Capture(Photo::new(device, size, background)?)
                };
                let targets = Targets::new(
                    device,
                    size,
                    shadow,
                    lamp_shadow,
                    sampling,
                    background,
                    shading == Shading::Settlement,
                )?;
                Ok((queue, output, targets, direct_queue))
            };
            let parallel = upload::use_worker(world.len(), budget);
            let ((mut queue, output, targets, direct_queue), prepared) =
                upload::with_landscape(device, world, parallel, setup)?;
            let landscape_worker = prepared.is_some();
            let mut resident = [None, None, None];
            if !world.is_empty() {
                let slot = queue.start()?;
                let mut sources = prepared.into_iter().flatten();
                for (layer, page) in [Layer::Landscape, Layer::Detail]
                    .into_iter()
                    .zip(world.chunks(PAGE))
                {
                    let mesh = match sources.next() {
                        Some(source) => mesh_view(source.record(device, slot)?, page.len()),
                        None => record_mesh(device, slot, page)?,
                    };
                    resident[layer as usize] = Some(mesh);
                }
            }
            Ok((
                queue,
                output,
                targets,
                resident,
                landscape_worker,
                direct_queue,
                start.elapsed(),
            ))
        };
        let (
            pipeline,
            (queue, output, targets, resident, landscape_worker, direct_queue, resource_time),
            timing,
        ) = Pipeline::with_resources(
            device,
            format,
            program,
            budget > 1,
            cache,
            prepare_resources,
        )?;
        let preparation = Preparation {
            early_device,
            platform_started: started,
            platform_wait,
            platform: elapsed,
            calls,
            pipelines: timing.pipelines,
            scene_pipeline: timing.scene,
            pipeline_owner: timing.owner,
            pipeline_threads: timing.threads,
            direct_queue,
            landscape_worker,
            pipeline_wait: timing.wait,
            resources: resource_time,
        };
        let resources = Resources {
            shading,
            contacts: matches!(shading, Shading::Valley { .. } | Shading::Settlement)
                .then_some([0; 256]),
            pipeline,
            targets,
            output,
            background,
            resident,
            uploads: std::array::from_fn(|_| Upload::default()),
            rig: None,
            images: None,
            posed: [false; IN_FLIGHT],
            size,
            timings: None,
            usable: true,
        };
        let mut stage = Self(Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(resources),
        });
        if !world.is_empty() {
            // The lifetime now owns every referenced object, including on a failed signal.
            stage.0.queue.submit()?;
        }
        Ok((stage, preparation))
    }

    /// Stream a new valley district on the direct queue. Discard contact
    /// positions with the old origin. Lamp shadow caches need a fixed world.
    pub fn replace_valley(&mut self, vertices: &[u8], origin_m: [i32; 2]) -> Result<()> {
        let r = &self.0.resources;
        ensure!(
            matches!(r.shading, Shading::Valley { .. }) && r.targets.lamp.is_none(),
            "Expected a valley stage without a cached lamp"
        );
        self.upload_world(vertices)?;
        let r = &mut self.0.resources;
        r.shading = Shading::Valley { origin_m };
        r.contacts = Some([0; 256]);
        Ok(())
    }

    /// Replace an expedition landscape without changing the camera targets,
    /// static rig or surface. A cached lamp requires rebuilding the stage.
    pub fn replace_painted(&mut self, vertices: &[u8]) -> Result<()> {
        let r = &self.0.resources;
        ensure!(
            matches!(r.shading, Shading::Painted) && r.targets.lamp.is_none(),
            "Expected a painted stage without a cached lamp"
        );
        self.upload_world(vertices)
    }

    fn upload_world(&mut self, world: &[u8]) -> Result<()> {
        self.upload_resident(world, Layer::Landscape)
    }

    /// Replace only the trees, buildings and resources that change between orders.
    /// An empty slice removes this layer. The immutable landscape stays resident.
    pub fn replace_scenery(&mut self, vertices: &[u8]) -> Result<()> {
        ensure!(
            self.0.resources.shading == Shading::Settlement,
            "Scenery requires a settlement stage"
        );
        self.upload_resident(vertices, Layer::Scenery)
    }

    fn upload_resident(&mut self, world: &[u8], target: Layer) -> Result<()> {
        ensure!(
            (target == Layer::Scenery || !world.is_empty())
                && world.len() <= PAGE
                && world.len().is_multiple_of(3 * STRIDE as usize),
            "Expected resident triangles within 128 MiB"
        );
        let Lifetime {
            platform,
            queue,
            resources: r,
        } = &mut self.0;
        ensure!(r.usable, "Stage session interrupted");
        let i = queue.index();
        let sampling = r.targets.sampling;
        let posed = r.posed[i];
        retire(queue, platform, i, &mut r.timings, sampling, posed)?;
        r.usable = false;
        let slot = queue.start()?;
        let uploaded = if world.is_empty() {
            None
        } else {
            Some(record_mesh(&platform.device, slot, world)?)
        };
        let layer = &mut r.resident[target as usize];
        if let Some((prior, _)) = std::mem::replace(layer, uploaded) {
            // The transfer's fence also covers every earlier draw of the
            // previous buffer on this queue. Keep it alive through that fence.
            slot.uploads.push(prior);
        }
        if let Some(lamp) = &r.targets.lamp {
            lamp.invalidate();
        }
        r.posed[i] = false;
        queue.submit()?;
        r.usable = true;
        Ok(())
    }

    /// Attach immutable packed parts once. Each span gives the first index
    /// in words and the triangle-list index count after that part's points.
    pub fn with_rig(mut self, book: &[u8], spans: &[(u32, u32)]) -> Result<Self> {
        let inner = &mut self.0;
        ensure!(
            inner.resources.usable && inner.resources.rig.is_none(),
            "Stage cannot accept a rig"
        );
        let i = inner.queue.index();
        let r = &mut *inner.resources;
        retire(
            &mut inner.queue,
            &inner.platform,
            i,
            &mut r.timings,
            r.targets.sampling,
            r.posed[i],
        )?;
        r.rig = Some(rig::Rig::new(
            &inner.platform.device,
            inner.queue.start()?,
            book,
            spans,
        )?);
        inner.queue.submit()?;
        Ok(self)
    }

    /// Snapshot of graphics PSO reuse and any outstanding device-local write.
    pub fn pipeline_cache(&self) -> Value {
        let pipeline = &self.0.resources.pipeline;
        let mut info = pipeline.report.info();
        info["slot"] = pipeline.slot.into();
        info["scene_dxil_bytes"] = pipeline.scene_dxil_bytes.into();
        info
    }

    pub fn info(&self) -> Result<Value> {
        let mut info = self.0.platform.describe()?;
        info["stage_rig"] = self.0.resources.rig.is_some().into();
        info["stage_samples"] = self.0.resources.targets.sampling.count().into();
        info["lamp_shadow_size"] = self
            .0
            .resources
            .targets
            .lamp
            .as_ref()
            .map_or(0, |l| l.side)
            .into();
        if let Some(map) = &self.0.resources.targets.lamp {
            info["lamp_rebuilds"] = map.updates.get().into();
            info["lamp_reuses"] = map.copies.get().into();
        }
        Ok(info)
    }
    /// Replace up to sixteen local (x, y, z, radius) ground occluders in metres.
    /// Each valley frame copies this list into its own upload slot. An empty
    /// list clears the effect. Failed edits leave the previous list intact.
    pub fn set_ground_contacts(&mut self, points: &[[f32; 4]]) -> Result<()> {
        ensure!(
            matches!(self.0.resources.shading, Shading::Valley { .. }),
            "Ground contacts require a valley stage"
        );
        let contacts = self
            .0
            .resources
            .contacts
            .as_mut()
            .context("Ground contacts require a valley stage")?;
        ensure!(points.len() <= 16, "Too many ground contacts");
        let mut block = [0; 256];
        for (&[x, y, z, r], dst) in points.iter().zip(block.as_chunks_mut::<16>().0) {
            ensure!(
                [x, y, z].iter().all(|v| v.is_finite()) && (0.01..=4.).contains(&r),
                "Invalid ground contact"
            );
            dst.copy_from_slice([x, y, z, 1. / (r * r)].map(f32::to_le_bytes).as_flattened());
        }
        *contacts = block;
        Ok(())
    }

    pub fn timings(&self) -> Option<Timings> {
        self.0.resources.timings
    }

    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        let Lifetime {
            platform,
            queue,
            resources: r,
        } = &mut self.0;
        ensure!(r.usable, "Stage session interrupted");
        let r = &mut **r;
        let Output::Display(display) = &mut r.output else {
            anyhow::bail!("Stage capture size is fixed")
        };
        // Allocate first. If DXGI rejects a resize the old depth view remains valid.
        let replacement = if !size.contains(&0) && size != r.size {
            ensure!(
                size.into_iter().all(|v| v <= 8192),
                "Stage window exceeds 8192 pixels per axis"
            );
            let sampling = r.targets.sampling;
            let new_depth = Texture::depth(&platform.device, size, 1, sampling.count())?;
            let new_msaa = Multisample::new(&platform.device, size, sampling, r.background)?;
            Some((new_depth, new_msaa))
        } else {
            None
        };
        display.resize(platform, queue, size)?;
        if let Some((depth, msaa)) = replacement {
            // Surface::resize idled the shared queue before replacing the back buffers.
            depth.dsv(&platform.device, r.targets.dsv.cpu(0), 0, false);
            if let Some(target) = &msaa {
                target
                    .colour
                    .srv(&platform.device, r.targets.srv.cpu(3), false);
            }
            r.targets.msaa = msaa;
            r.targets.depth = depth;
            r.size = size;
        }
        Ok(())
    }

    pub fn present(&mut self, frame: &Frame<'_>) -> Result<Presentation> {
        self.present_posed(frame, Pose::default())
    }

    pub fn present_posed<'a>(
        &mut self,
        frame: &Frame<'_>,
        layers: impl Into<Layers<'a>>,
    ) -> Result<Presentation> {
        ensure!(
            matches!(self.0.resources.output, Output::Display(_)),
            "Expected a window stage"
        );
        self.render(frame, layers.into(), false, None, &[])
    }

    /// Render a synchronous offscreen sample without copying colour back to the CPU.
    pub fn measure(&mut self, frame: &Frame<'_>) -> Result<Timings> {
        self.measure_posed(frame, Pose::default())
    }

    pub fn measure_posed<'a>(
        &mut self,
        frame: &Frame<'_>,
        layers: impl Into<Layers<'a>>,
    ) -> Result<Timings> {
        ensure!(
            matches!(self.0.resources.output, Output::Capture(_)),
            "Expected an offscreen stage"
        );
        self.render(frame, layers.into(), false, None, &[])?;
        self.timings().context("Missing stage sample timings")
    }

    /// Returns tightly packed RGBA8 sRGB pixels in top-to-bottom order.
    pub fn capture(&mut self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        self.capture_posed(frame, Pose::default())
    }

    pub fn capture_posed<'a>(
        &mut self,
        frame: &Frame<'_>,
        layers: impl Into<Layers<'a>>,
    ) -> Result<Vec<u8>> {
        self.read_frame(frame, layers.into(), None, &[])
    }
    fn read_frame(
        &mut self,
        frame: &Frame<'_>,
        layers: Layers<'_>,
        settlement: Option<&SettlementView<'_>>,
        draws: &[Textured<'_>],
    ) -> Result<Vec<u8>> {
        ensure!(
            matches!(self.0.resources.output, Output::Capture(_)),
            "Expected an offscreen stage"
        );
        self.render(frame, layers, true, settlement, draws)?;
        let Output::Capture(photo) = &mut self.0.resources.output else {
            unreachable!()
        };
        let read = photo.pending.take().context("Missing stage readback")?;
        // SAFETY: render retired this submission and its entire texture copy.
        unsafe { read.packed() }
    }

    fn render(
        &mut self,
        frame: &Frame<'_>,
        Layers { pose, particles }: Layers<'_>,
        readback: bool,
        settlement: Option<&SettlementView<'_>>,
        draws: &[Textured<'_>],
    ) -> Result<Presentation> {
        let Lifetime {
            platform,
            queue,
            resources: r,
        } = &mut self.0;
        let r = &mut **r;
        ensure!(r.usable, "Stage session interrupted");
        ensure!(
            particles.is_empty() || r.pipeline.particles.is_some(),
            "Particles require a painted stage"
        );
        r.check_draws(draws)?;
        let (resource, rtv, window) = match &r.output {
            Output::Display(display) => {
                let Some(buffer) = display.current()? else {
                    return Ok(Presentation::Suspended);
                };
                (&buffer.resource, buffer.rtv, true)
            }
            Output::Capture(photo) => (&photo.colour.raw, photo.rtv.cpu(0), false),
        };
        let lamp_side = r.targets.lamp.as_ref().map_or(0, |l| l.side);
        let globals = frame
            .light
            .pack(r.size, r.targets.side, lamp_side, r.shading)?;
        let i = queue.index();
        retire(
            queue,
            platform,
            i,
            &mut r.timings,
            r.targets.sampling,
            r.posed[i],
        )?;
        let work = if pose.joints.is_empty() && pose.tiles.is_empty() {
            None
        } else {
            Some(
                r.rig
                    .as_mut()
                    .context("Stage requires a character book")?
                    .prepare(&platform.device, i, pose)?,
            )
        };
        let view = settlement.map(SettlementView::pack).transpose()?;
        let bindings = r.uploads[i].write(
            &platform.device,
            &globals,
            view.as_ref().or(r.contacts.as_ref()),
            frame,
            particles,
            draws,
        )?;
        // A failed submit or signal can leave a live command list without a
        // fence value. Do not touch that slot or its mapped storage again.
        r.usable = false;
        let slot = queue.start()?;
        if let Some(wind) = &mut r.targets.wind {
            wind.update(&slot.list, i, settlement.and_then(|s| s.wind))?;
        }
        if window {
            transition(
                &slot.list,
                resource,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
        }
        r.posed[i] = work.is_some();
        let posed = work.map(|w| {
            slot.stamps.mark(&slot.list);
            r.rig
                .as_ref()
                .expect("Prepared character rig")
                .dispatch(slot, w)
        });
        r.draw(slot, &bindings, posed.as_ref(), rtv, frame, draws);
        if window {
            transition(
                &slot.list,
                resource,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            );
        }
        let result = match &mut r.output {
            Output::Display(display) => queue.execute(|| display.present())?,
            Output::Capture(photo) => {
                if readback {
                    let colour = &photo.colour.raw;
                    transition(
                        &slot.list,
                        colour,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                    );
                    photo.pending = Some(transfer::readback(
                        &platform.device,
                        &slot.list,
                        colour,
                        0,
                        1,
                    )?);
                    transition(
                        &slot.list,
                        colour,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    );
                }
                let expected = queue.submit()?;
                retire(
                    queue,
                    platform,
                    i,
                    &mut r.timings,
                    r.targets.sampling,
                    r.posed[i],
                )?;
                ensure!(
                    r.timings.is_some_and(|t| t.submission == expected),
                    "Stage submission did not retire"
                );
                Presentation::Submitted
            }
        };
        r.usable = true;
        Ok(result)
    }

    pub fn finish(&mut self) -> Result<u64> {
        let Lifetime {
            platform,
            queue,
            resources,
        } = &mut self.0;
        queue.idle(platform)?;
        let sampling = resources.targets.sampling;
        for i in 0..IN_FLIGHT {
            let posed = resources.posed[i];
            retire(queue, platform, i, &mut resources.timings, sampling, posed)?;
        }
        platform.check_messages()
    }
}

fn retire(
    queue: &mut Queue,
    platform: &Platform,
    index: usize,
    timings: &mut Option<Timings>,
    sampling: Sampling,
    posed: bool,
) -> Result<()> {
    if let Some((submission, values)) = queue.retire(platform, index)?
        && !values.is_empty()
        && timings.is_none_or(|t| t.submission < submission)
    {
        let (resolve_ns, passes) = if sampling == Sampling::Four {
            let (&resolve, passes) = values.split_last().context("Missing resolve timestamp")?;
            (resolve, passes)
        } else {
            (0, &values[..])
        };
        let (pose_ns, passes) = if posed {
            let (&pose, rest) = passes.split_first().context("Missing pose timestamp")?;
            (pose, rest)
        } else {
            (0, passes)
        };
        let (shadow_ns, lamp_ns, scene_ns, overlay_ns) = match *passes {
            [shadow, scene, hud] => (shadow, 0, scene, hud),
            [shadow, lamp, scene, hud] => (shadow, lamp, scene, hud),
            _ => anyhow::bail!("Incomplete stage timestamps"),
        };
        *timings = Some(Timings {
            submission,
            pose_ns,
            shadow_ns,
            lamp_ns,
            scene_ns,
            overlay_ns,
            resolve_ns,
        });
    }
    Ok(())
}

fn draw(list: &ID3D12GraphicsCommandList, view: &D3D12_VERTEX_BUFFER_VIEW) {
    // SAFETY: Only validated triangle lists are bound. Each slot retains the
    // underlying resource and the draw stays within the exact vertex view.
    unsafe {
        list.IASetVertexBuffers(0, Some(std::slice::from_ref(view)));
        list.DrawInstanced(view.SizeInBytes / STRIDE, 1, 0, 0);
    }
}

impl Resources<'_> {
    fn draw(
        &self,
        slot: &mut Slot,
        bindings: &Bindings,
        posed: Option<&D3D12_VERTEX_BUFFER_VIEW>,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        frame: &Frame<'_>,
        draws: &[Textured<'_>],
    ) {
        let light = &frame.light;
        let [r, g, b] = self.background;
        let list = &slot.list;
        let targets = &self.targets;
        let pipeline = &self.pipeline;
        let destination = rtv;
        let rtv = targets.msaa.as_ref().map_or(destination, |m| m.rtv.cpu(0));
        let world = |actors: Option<&D3D12_VERTEX_BUFFER_VIEW>| {
            for (_, view) in self.resident.iter().flatten() {
                draw(list, view);
            }
            if let Some(view) = actors {
                draw(list, view);
            }
            if let Some(view) = posed {
                draw(list, view);
            }
        };
        let depth = targets.dsv.cpu(0);
        let shadow = targets.dsv.cpu(1);
        slot.stamps.mark(list);
        objects::viewport(list, [targets.side; 2]);
        // SAFETY: The slot owns the aligned frame CBV. The depth-only PSO
        // has no pixel shader and never references the shadow SRV.
        unsafe {
            list.SetGraphicsRootSignature(&pipeline.root);
            list.SetGraphicsRootConstantBufferView(0, bindings.globals);
            list.SetDescriptorHeaps(&[Some(targets.srv.raw.clone())]);
            if targets.wind.is_some() {
                list.SetGraphicsRootDescriptorTable(4, targets.srv.gpu(4));
            }
            list.SetPipelineState(&pipeline.depth);
            list.OMSetRenderTargets(0, None, false, Some(&shadow));
            list.ClearDepthStencilView(shadow, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
        }
        world(bindings.actors.as_ref());
        transition(
            list,
            &targets.sun.raw,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
        slot.stamps.mark(list);
        let local = targets.lamp.as_ref().filter(|_| light.emission != [0.; 3]);
        if let Some(map) = local {
            map.render(
                list,
                pipeline.lamp.as_ref().expect("Lamp pipeline"),
                light,
                self.resident
                    .each_ref()
                    .map(|layer| layer.as_ref().map(|(_, view)| view)),
                [bindings.actors.as_ref(), posed],
            );
            slot.stamps.mark(list);
        }
        objects::viewport(list, self.size);
        // SAFETY: The tables map t0 to the sun and t1 to the rendered cube
        // or a null view. Both output views match the viewport and scene PSO.
        unsafe {
            list.SetGraphicsRootDescriptorTable(1, targets.srv.gpu(0));
            list.SetGraphicsRootDescriptorTable(
                2,
                targets.srv.gpu(if local.is_some() { 2 } else { 1 }),
            );
            list.SetPipelineState(&pipeline.scene);
            list.OMSetRenderTargets(1, Some(&rtv), false, Some(&depth));
            list.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1., 0, &[]);
            list.ClearRenderTargetView(rtv, &[r, g, b, 1.], None);
        }
        if draws.is_empty() {
            world(bindings.actors.as_ref());
        } else {
            let ordinary = frame.actors.len() as u32;
            let actors = bindings
                .actors
                .map(|view| D3D12_VERTEX_BUFFER_VIEW {
                    SizeInBytes: ordinary,
                    ..view
                })
                .filter(|_| ordinary > 0);
            world(actors.as_ref());
            self.draw_textured(list, bindings, ordinary, local.is_some(), draws);
        }
        if let Some(view) = &bindings.particles {
            // SAFETY: The painted PSO keeps the same targets, depth test and root
            // signature. Its depth write mask is zero and the slot owns the vertices.
            unsafe {
                list.SetPipelineState(pipeline.particles.as_ref().expect("Particle pipeline"));
            }
            draw(list, view);
        }
        if let Some(map) = local {
            map.finish(list);
        }
        slot.stamps.mark(list);
        if let Some(view) = &bindings.hud {
            // SAFETY: The overlay pixel shader uses no textures and its PSO
            // disables both depth testing and writes to destination alpha.
            unsafe {
                list.SetPipelineState(&pipeline.overlay);
                list.OMSetRenderTargets(1, Some(&rtv), false, None);
            }
            draw(list, view);
        }
        transition(
            list,
            &targets.sun.raw,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
        slot.stamps.mark(list);
        if let Some(msaa) = &targets.msaa {
            msaa.resolve(
                list,
                targets.srv.gpu(3),
                pipeline.resolve.as_ref().expect("Stage resolve pipeline"),
                destination,
            );
            slot.stamps.mark(list);
        }
    }
}

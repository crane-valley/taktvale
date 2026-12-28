use crate::{
    field::Field,
    lighting::{self, Bounce, Post, Reflections},
    post,
};

pub(crate) mod backend;
mod canopy;
pub(crate) mod pages;
#[cfg(feature = "studio-ui")]
pub(crate) mod panel;
#[cfg(feature = "fir-creek")]
pub(crate) mod timing;
mod water;
mod window;
#[cfg(feature = "fir-creek")]
pub(crate) mod woodland;
pub const SOURCE: &str = concat!(
    include_str!("wind.wgsl"),
    "\n",
    include_str!("scene.wgsl"),
    "\n",
    include_str!("field.wgsl"),
    "\n",
    include_str!("reflection.wgsl"),
    "\n",
    include_str!("post.wgsl"),
    "\n",
    include_str!("water.wgsl"),
    "\n",
    include_str!("forest.wgsl"),
    "\n",
    include_str!("cover.wgsl"),
    "\n",
    include_str!("particles.wgsl")
);
use crate::math::{Lens, V};
use crate::mesh::Mesh;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::sync::Arc;
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};
use winit::window::Window;

pub const W: u32 = 1280;
pub const H: u32 = 720;
pub(crate) const MSAA: u32 = 4;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const OFFSCREEN: TextureFormat = TextureFormat::Rgba8UnormSrgb;

mod frame;
pub use frame::{Frame, Mode, distribution};

struct Attachment {
    msaa: TextureView,
    format: TextureFormat,
    depth: TextureView,
    size: Extent3d,
}
pub(crate) fn attachment(
    device: &Device,
    size: Extent3d,
    format: TextureFormat,
    samples: u32,
    usage: TextureUsages,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: samples,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | usage,
        view_formats: &[],
    })
}
impl Attachment {
    fn new(device: &Device, w: u32, h: u32, format: TextureFormat) -> Self {
        let size = Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let buffer = |f| {
            attachment(device, size, f, MSAA, TextureUsages::empty())
                .create_view(&Default::default())
        };
        Self {
            msaa: buffer(format),
            format,
            depth: attachment(device, size, DEPTH, MSAA, TextureUsages::TEXTURE_BINDING)
                .create_view(&Default::default()),
            size,
        }
    }
}

pub struct Gpu {
    #[cfg(feature = "fir-creek")]
    woodland: Option<std::cell::RefCell<woodland::Renderer>>,
    device: Device,
    queue: Queue,
    air: crate::wind::gpu::Air,
    particles: std::cell::OnceCell<crate::particles::gpu::Particles>,
    shader: ShaderModule,
    scene_format: TextureFormat,
    shadow: TextureView,
    uniform: Buffer,
    sun_pipeline: RenderPipeline,
    pipeline: RenderPipeline,
    indexed: Option<(RenderPipeline, BindGroup)>,
    hud: RenderPipeline,
    group: BindGroup,
    light: BindGroup,
    world: Buffer,
    field: Field,
    pages: std::cell::RefCell<pages::Cache>,
    grove: Option<std::cell::RefCell<canopy::Grove>>,
    mirror: Option<water::Mirror>,
    effects: Option<post::Effects>,
    pub(crate) post: Post,
    pub(crate) reflections: Reflections,
    pub studio: crate::rig::Studio,
    stream: Option<std::cell::RefCell<crate::stream::Cache>>,
    look: lighting::Look,
    pub(crate) bounce: Bounce,
    pub(crate) passes: u8,
    pub(crate) levels: u8,
    pub(crate) controlled: bool,
    lamps: Vec<lighting::Lamp>,
    count: u32,
    targets: Attachment,
    pub info: AdapterInfo,
    pub(super) mesh_worker: bool,
    #[cfg(feature = "fir-creek")]
    compiler: Value,
    #[cfg(feature = "fir-creek")]
    instance_flags: InstanceFlags,
    surface: Option<(Surface<'static>, SurfaceConfiguration)>,
}

fn vertex_buffer(device: &Device, data: &[u8]) -> Buffer {
    device.create_buffer_init(&BufferInitDescriptor {
        label: None,
        contents: data,
        usage: BufferUsages::VERTEX | BufferUsages::STORAGE,
    })
}
fn pipeline(
    device: &Device,
    shader: &ShaderModule,
    vertex: &str,
    fragment: Option<&str>,
    format: TextureFormat,
) -> RenderPipeline {
    let ui = vertex == "hud";
    let light = fragment.is_none();
    let vertices = vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32];
    let foliage = vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32,
                                      4=>Float32x3,5=>Float32x3,6=>Float32x3,7=>Float32];
    let overlay = vertex_attr_array![0=>Float32x2,1=>Float32x4];
    let indexed = vertex_attr_array![0=>Float32x3,1=>Sint8x4,2=>Sint16x4];
    let (stride, attributes): (u64, &[VertexAttribute]) = match vertex {
        "hud" => (24, &overlay),
        "page" => (24, &indexed),
        "ground_cover" | "ground_shadow" => (80, &foliage),
        _ => (40, &vertices),
    };
    let layout = VertexBufferLayout {
        array_stride: stride,
        step_mode: VertexStepMode::Vertex,
        attributes,
    };
    let roots = vertex_attr_array![4=>Uint32];
    let layouts = [
        layout,
        VertexBufferLayout {
            array_stride: 4,
            step_mode: VertexStepMode::Instance,
            attributes: &roots,
        },
    ];
    let count = if matches!(vertex, "canopy" | "canopy_shadow") {
        2
    } else {
        1
    };
    let targets = [Some(ColorTargetState {
        format,
        blend: ui.then_some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    })];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(vertex),
        layout: None,
        vertex: VertexState {
            module: shader,
            entry_point: Some(vertex),
            buffers: &layouts[..count],
            compilation_options: Default::default(),
        },
        primitive: PrimitiveState::default(),
        depth_stencil: (!ui || lighting::get().finish() == Post::Off).then_some(
            DepthStencilState {
                format: DEPTH,
                depth_write_enabled: !ui,
                depth_compare: if ui {
                    CompareFunction::Always
                } else {
                    CompareFunction::LessEqual
                },
                stencil: Default::default(),
                bias: if light {
                    DepthBiasState {
                        constant: 2,
                        slope_scale: 1.6,
                        clamp: 0.,
                    }
                } else {
                    Default::default()
                },
            },
        ),
        multisample: MultisampleState {
            count: if light || fragment == Some("mirror") {
                1
            } else {
                MSAA
            },
            ..Default::default()
        },
        fragment: match (vertex, fragment) {
            ("canopy_shadow", None) => Some("leaf_mask"),
            ("canopy", Some("mirror")) => Some("leaf_mirror"),
            ("canopy", Some("follow")) => Some("leaf_follow"),
            ("canopy", Some("colour")) => Some("leaf_lit"),
            _ => fragment,
        }
        .map(|name| FragmentState {
            module: shader,
            entry_point: Some(name),
            targets: if light { &[] } else { &targets },
            compilation_options: Default::default(),
        }),
        cache: None,
        multiview: None,
    })
}

impl Gpu {
    pub async fn new(window: Option<Arc<Window>>, geometry: &Mesh) -> Result<Self> {
        Self::open(window, geometry, [W, H], false).await
    }

    pub async fn camera(geometry: &Mesh, size: [u32; 2]) -> Result<Self> {
        ensure!(
            matches!(size, [W, H] | [1920, 1080] | [2560, 1440] | [3840, 2160]),
            "Unsupported offscreen size"
        );
        Self::open(None, geometry, size, false).await
    }

    async fn open(
        window: Option<Arc<Window>>,
        geometry: &Mesh,
        extent: [u32; 2],
        framed: bool,
    ) -> Result<Self> {
        Self::open_prepared(window, geometry, extent, framed, None, false).await
    }

    pub(super) async fn open_prepared(
        window: Option<Arc<Window>>,
        geometry: &Mesh,
        extent: [u32; 2],
        framed: bool,
        prepared: Option<Instance>,
        allow_mesh_worker: bool,
    ) -> Result<Self> {
        #[cfg(feature = "fir-creek")]
        let selection = &geometry.creek_backend;
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        ensure!(
            geometry.creek_native.is_none(),
            "Native requests cannot use the reference device"
        );
        #[cfg(feature = "fir-creek")]
        let (expected_backend, descriptor) = selection.descriptor();
        #[cfg(not(feature = "fir-creek"))]
        let (expected_backend, descriptor) = (Backend::Vulkan, backend::vulkan());
        let instance = match prepared {
            Some(instance) => {
                ensure!(
                    expected_backend == Backend::Vulkan,
                    "Expected a Vulkan scene"
                );
                instance
            }
            None => Instance::new(&descriptor),
        };
        let surface = window
            .as_ref()
            .map(|w| instance.create_surface(w.clone()))
            .transpose()?;
        let adapter = instance
            .request_adapter(&RequestAdapterOptions {
                compatible_surface: surface.as_ref(),
                power_preference: PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .with_context(|| {
                format!("No compatible {expected_backend:?} adapter with the selected compiler")
            })?;
        let info = adapter.get_info();
        ensure!(
            info.backend == expected_backend,
            "Expected {expected_backend:?} adapter, got {:?}",
            info.backend
        );
        #[cfg(feature = "fir-creek")]
        let creek = geometry.creek.is_some();
        #[cfg(not(feature = "fir-creek"))]
        let creek = false;
        let required_features = if creek {
            ensure!(
                adapter
                    .features()
                    .contains(Features::TEXTURE_COMPRESSION_BC),
                "Fir Creek needs BC texture support"
            );
            Features::TEXTURE_COMPRESSION_BC
        } else {
            Features::empty()
        };
        #[cfg(feature = "fir-creek")]
        let required_features = if creek && geometry.creek_timestamps {
            required_features | timing::supported(adapter.features())
        } else {
            required_features
        };
        let (device, queue) = adapter
            .request_device(&DeviceDescriptor {
                required_features,
                ..Default::default()
            })
            .await?;
        let (width, height) = window
            .map(|w| {
                let s = w.inner_size();
                (s.width.max(1), s.height.max(1))
            })
            .unwrap_or(extent.into());
        let mut format = OFFSCREEN;
        let surface = if let Some(surface) = surface {
            let mut config = surface
                .get_default_config(&adapter, width, height)
                .context("No display configuration")?;
            format = surface
                .get_capabilities(&adapter)
                .formats
                .into_iter()
                .find(TextureFormat::is_srgb)
                .context("No sRGB surface")?;
            config.format = format;
            config.present_mode = PresentMode::AutoVsync;
            surface.configure(&device, &config);
            Some((surface, config))
        } else {
            None
        };
        let (width, height) = if framed {
            format = OFFSCREEN;
            (W, H)
        } else {
            (width, height)
        };
        let targets = Attachment::new(
            &device,
            width,
            height,
            if creek { post::HDR } else { format },
        );
        let shadow_side = if creek { 1 } else { 2048 };
        let shadow = attachment(
            &device,
            Extent3d {
                width: shadow_side,
                height: shadow_side,
                depth_or_array_layers: 1,
            },
            DEPTH,
            1,
            TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let camera_buffer = || {
            device.create_buffer(&BufferDescriptor {
                label: Some("Camera and light"),
                size: lighting::BYTES,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniform = camera_buffer();
        let sampler = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        ensure!(
            geometry.data.len() as u64 <= device.limits().max_buffer_size,
            "Scenery exceeds the adapter buffer limit. Load a mesh archive or select lean quality."
        );
        let bounce = lighting::get().bounce();
        let levels = lighting::get().levels();
        let post = lighting::get().finish();
        let entry = if geometry.cutaway { "follow" } else { "colour" };
        let level = water::height(geometry, lighting::get());
        let main_entry = if level.is_some() {
            if geometry.cutaway {
                "basin_follow"
            } else {
                "basin"
            }
        } else {
            entry
        };
        let data = &geometry.data;
        let upload = || vertex_buffer(&device, data);
        let module = || {
            device.create_shader_module(ShaderModuleDescriptor {
                label: Some("Expedition"),
                source: ShaderSource::Wgsl(SOURCE.into()),
            })
        };
        let grid = |shader: &ShaderModule, world: &Buffer| {
            Field::new(
                &device,
                shader,
                &uniform,
                &shadow,
                world,
                if creek { 0 } else { levels },
            )
        };
        let pipelines = |shader: &ShaderModule| {
            let sun = pipeline(&device, shader, "shadow", None, format);
            let hud = pipeline(&device, shader, "hud", Some("overlay"), format);
            let effects = (post != Post::Off && !creek).then(|| {
                post::Effects::new(
                    &device,
                    shader,
                    format,
                    &uniform,
                    &targets.depth,
                    &shadow,
                    targets.size,
                )
            });
            let scene_format = if effects.is_some() { post::HDR } else { format };
            let main = pipeline(&device, shader, "scene", Some(main_entry), scene_format);
            (sun, hud, effects, scene_format, main)
        };
        // Only the lighting grid needs the world buffer. Keep shader and
        // pipeline creation on the caller while the immutable mesh is copied.
        let (
            shader,
            world,
            field,
            (sun_pipeline, hud, effects, scene_format, standard),
            mesh_worker,
        ) = std::thread::scope(|scope| -> Result<_> {
            if allow_mesh_worker
                && !creek
                && let Ok(worker) = std::thread::Builder::new()
                    .name("world-buffer".into())
                    .spawn_scoped(scope, upload)
            {
                let shader = module();
                let programs = pipelines(&shader);
                let world = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("World buffer worker panicked"))?;
                let field = grid(&shader, &world)?;
                return Ok((shader, world, field, programs, true));
            }
            let shader = module();
            let world = upload();
            let field = grid(&shader, &world)?;
            let programs = pipelines(&shader);
            Ok((shader, world, field, programs, false))
        })?;
        let air = crate::wind::gpu::Air::new(&device);
        let shadow_binding = |pipe: &RenderPipeline| {
            device.create_bind_group(&BindGroupDescriptor {
                label: Some("Sun and wind"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    air.map(),
                    air.filter(),
                ],
            })
        };
        let light = shadow_binding(&sun_pipeline);
        let bind_geometry = |pipeline: &RenderPipeline, uniform: &Buffer| {
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&shadow),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&sampler),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(&field.views[0]),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::Sampler(&field.sampler),
                    },
                    BindGroupEntry {
                        binding: 18,
                        resource: BindingResource::TextureView(&field.views[1]),
                    },
                    BindGroupEntry {
                        binding: 19,
                        resource: BindingResource::TextureView(&field.views[2]),
                    },
                    BindGroupEntry {
                        binding: 22,
                        resource: BindingResource::TextureView(field.radiance(1)),
                    },
                    BindGroupEntry {
                        binding: 23,
                        resource: BindingResource::TextureView(field.radiance(2)),
                    },
                    BindGroupEntry {
                        binding: 24,
                        resource: BindingResource::TextureView(field.radiance(3)),
                    },
                    air.map(),
                    air.filter(),
                ],
            })
        };
        let group = bind_geometry(&standard, &uniform);
        let mirror = level.map(|y| {
            let pipeline = pipeline(&device, &shader, "scene", Some("mirror"), post::HDR);
            let uniform = camera_buffer();
            let group = bind_geometry(&pipeline, &uniform);
            let targets = water::Targets::new(&device, targets.size, &standard);
            water::Mirror {
                y,
                uniform,
                group,
                pipeline,
                targets,
            }
        });
        let grove = if geometry.forest {
            let passes = |vertex: &str, shadow: &str| {
                let plant_pass = |frag, fmt, camera: &Buffer| {
                    let pipe = pipeline(&device, &shader, vertex, Some(frag), fmt);
                    let group = bind_geometry(&pipe, camera);
                    (pipe, group)
                };
                let depth = pipeline(&device, &shader, shadow, None, format);
                let group = shadow_binding(&depth);
                canopy::Pipelines {
                    sun: (depth, group),
                    view: plant_pass(entry, scene_format, &uniform),
                    reflection: mirror
                        .as_ref()
                        .map(|m| plant_pass("mirror", post::HDR, &m.uniform)),
                }
            };
            let cover = crate::cover::get()
                .enabled()
                .then(|| passes("ground_cover", "ground_shadow"));
            Some(std::cell::RefCell::new(canopy::Grove::new(
                &device,
                &queue,
                passes("canopy", "canopy_shadow"),
                cover,
            )?))
        } else {
            None
        };
        let indexed = geometry
            .archive
            .as_ref()
            .is_some_and(|a| a.indexed)
            .then(|| {
                let pages = pipeline(&device, &shader, "page", Some(entry), scene_format);
                let group = bind_geometry(&pages, &uniform);
                (pages, group)
            });
        let count = geometry.count();
        let stream = geometry
            .archive
            .as_ref()
            .map(|a| crate::stream::Cache::new(&device, a))
            .transpose()?
            .map(std::cell::RefCell::new);
        let studio = crate::rig::Studio::new(&device)?;
        let gpu = Self {
            #[cfg(feature = "fir-creek")]
            woodland: None,
            studio,
            mesh_worker,
            effects,
            post,
            device,
            queue,
            world,
            stream,
            pages: Default::default(),
            grove,
            mirror,
            field,
            bounce,
            controlled: false,
            look: lighting::get(),
            reflections: lighting::get().specular(),
            passes: lighting::get().passes(),
            levels,
            lamps: geometry.lights.clone(),
            count,
            air,
            particles: Default::default(),
            shader,
            scene_format,
            shadow,
            uniform,
            sun_pipeline,
            pipeline: standard,
            indexed,
            hud,
            group,
            light,
            targets,
            info,
            #[cfg(feature = "fir-creek")]
            compiler: selection.compiler(),
            #[cfg(feature = "fir-creek")]
            instance_flags: descriptor.flags,
            surface,
        };
        #[cfg(feature = "fir-creek")]
        if let Some(site) = &geometry.creek {
            let mut gpu = gpu;
            gpu.woodland = Some(std::cell::RefCell::new(woodland::Renderer::new(
                &gpu,
                site.clone(),
                format,
            )?));
            return Ok(gpu);
        }
        Ok(gpu)
    }

    #[cfg(feature = "fir-creek")]
    pub(crate) fn comparison(&self) -> Value {
        let info = &self.info;
        let format = self
            .surface
            .as_ref()
            .map_or(OFFSCREEN, |(_, config)| config.format);
        json!({
            "implementation":"wgpu", "wgpu_version":backend::WGPU_VERSION, "hal_version":backend::HAL_VERSION,
            "compiler":self.compiler, "scene_msaa":MSAA,
            "instance_flags":format!("{:?}", self.instance_flags),
            "device_features":format!("{:?}", self.device.features()),
            "adapter":{"name":info.name,"backend":format!("{:?}",info.backend), "device":info.device,
                "vendor":info.vendor,"driver":info.driver,"driver_info":info.driver_info,
                "device_type":format!("{:?}",info.device_type)},
            "target":{"kind":if self.surface.is_some() {"surface"} else {"offscreen"},
                "format":format!("{format:?}"),"srgb":format.is_srgb(),"sample_count":1},
        })
    }

    pub fn water_view(&self) -> Value {
        self.mirror
            .as_ref()
            .map_or(Value::Null, water::Mirror::record)
    }
    pub fn field_bytes(&self) -> u64 {
        self.field.bytes()
    }

    pub fn cycle_levels(&mut self) -> String {
        let available = self.look.levels();
        if available == 0 {
            return String::from("Launch with --gi on to inspect the grids");
        }
        self.levels = self.levels % available + 1;
        if self.bounce == Bounce::Off {
            self.bounce = Bounce::On;
        }
        #[cfg(feature = "fir-creek")]
        if self.woodland.is_some() {
            return format!("Ground bounce radii {} / {}", self.levels, available);
        }
        format!("Diffuse light grids {} / {}", self.levels, available)
    }

    pub fn cycle_reflections(&mut self) -> String {
        if self.look.bounce() == Bounce::Off {
            return String::from("Launch with --gi on to inspect reflections");
        }
        if self.bounce != Bounce::On {
            self.bounce = Bounce::On;
            self.reflections = Reflections::On;
        } else {
            self.reflections = self.reflections.next();
        }
        format!("Reflections {}", self.reflections.name())
    }
    pub fn cycle_post(&mut self) -> String {
        let available = self.effects.is_some();
        #[cfg(feature = "fir-creek")]
        let available = available || self.woodland.is_some();
        if !available {
            return String::from("Launch with --post on to inspect the effects");
        }
        self.post = self.post.next();
        if self.reflections == Reflections::Only {
            self.reflections = Reflections::On;
        }
        format!("Post {}", self.post.name())
    }
    pub fn post_bytes(&self) -> u64 {
        if self.effects.is_some() {
            post::storage(self.targets.size)
        } else {
            0
        }
    }
    pub fn cycle_bounces(&mut self) -> String {
        if self.passes == 0 {
            return String::from("Launch with --gi on to inspect the bounce");
        }
        self.passes = 3 - self.passes;
        if self.bounce == Bounce::Off {
            self.bounce = Bounce::On;
        }
        format!("Diffuse bounces {}", self.passes)
    }
    pub(crate) fn set_light(&mut self, light: u8) {
        self.look.light = light;
    }
    pub fn cycle_light(&mut self, indirect: bool) -> String {
        if indirect {
            if self.look.bounce() == Bounce::Off {
                return String::from("Launch with --gi on to inspect the bounce");
            }
            self.bounce = self.bounce.next();
            if self.reflections == Reflections::Only {
                self.reflections = Reflections::On;
            }
        } else {
            self.look.light = (self.look.light + 1) % 3;
        }
        format!(
            "{} / GI {:?}",
            ["Day", "Dusk", "Night"][self.look.light as usize],
            self.bounce
        )
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Some((surface, config)) = &mut self.surface
            && w > 0
            && h > 0
        {
            config.width = w;
            config.height = h;
            surface.configure(&self.device, config);
            self.targets = Attachment::new(&self.device, w, h, self.targets.format);
            #[cfg(feature = "fir-creek")]
            if let Some(w) = &self.woodland {
                w.borrow_mut().resize(self);
            }
            if let Some(m) = self.mirror.as_mut() {
                m.targets = water::Targets::new(&self.device, self.targets.size, &self.pipeline);
            }
            if let Some(effects) = self.effects.as_mut() {
                effects.resize(
                    &self.device,
                    &self.uniform,
                    &self.targets.depth,
                    &self.shadow,
                    self.targets.size,
                );
            }
        }
    }
    pub fn aspect(&self) -> f32 {
        self.targets.size.width as f32 / self.targets.size.height as f32
    }
    pub fn page_stats(&self) -> Value {
        #[cfg(feature = "fir-creek")]
        if let Some(w) = &self.woodland {
            return w.borrow().stats(&self.air);
        }
        let mut stats = self.pages.borrow().stats();
        stats["wind"] = self.air.stats();
        if let Some(p) = self.particles.get() {
            stats["particles"] = p.stats();
        }
        if let Some(grove) = &self.grove {
            let grove = grove.borrow();
            stats["vegetation"] = grove.stats();
            stats["terrain_and_vegetation_bytes"] =
                json!(stats["bytes"].as_u64().unwrap() + grove.bytes() as u64);
        }
        stats
    }

    pub fn stream_stats(&self) -> serde_json::Value {
        self.stream
            .as_ref()
            .map(|v| v.borrow().stats())
            .unwrap_or_default()
    }
    pub fn stream_view(&self) -> serde_json::Value {
        self.stream
            .as_ref()
            .map(|v| v.borrow().provenance())
            .unwrap_or_default()
    }
    fn draw(
        &self,
        frame: &Frame<'_>,
        target: &TextureView,
        settle: bool,
    ) -> Result<CommandEncoder> {
        #[cfg(feature = "fir-creek")]
        if let Some(w) = &self.woodland {
            return w
                .borrow_mut()
                .draw(self, frame, target, settle, Default::default());
        }
        if let Some(cache) = &self.stream {
            cache
                .borrow_mut()
                .prepare(&self.queue, frame.lens, self.targets.size.height, settle);
        }
        let specular =
            if frame.mode == Mode::Colour && !self.controlled && self.bounce == Bounce::On {
                self.reflections
            } else {
                Reflections::Off
            };
        let post = if frame.mode == Mode::Colour
            && !self.controlled
            && self.bounce != Bounce::Only
            && specular != Reflections::Only
        {
            self.post
        } else {
            Post::Off
        };
        let anchor = crate::field::align(frame.focus);
        let mut pages = self.pages.borrow_mut();
        let mut grove = self.grove.as_ref().map(|g| g.borrow_mut());
        let reserve = grove.as_ref().map_or(0, |g| g.bytes());
        let changed = pages.prepare(&self.device, frame.moving, !settle, reserve)?;
        if changed {
            self.field.invalidate();
        }
        let mirror = self.mirror.as_ref().filter(|mirror| {
            specular != Reflections::Off && frame.lens.eye.1 > mirror.y + Lens::NEAR
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some(g) = &mut grove {
            g.prepare(
                &self.queue,
                &mut encoder,
                frame,
                self.look,
                mirror.map(|m| water::flip(frame.lens, m.y)),
                changed,
            )?;
        }
        let globals = |lens: Lens, post: Post, specular: Reflections| {
            let mut globals = Vec::with_capacity(lighting::BYTES as usize);
            for (v, w) in [
                lens.eye,
                lens.right,
                lens.up,
                lens.forward,
                frame.focus,
                self.look.sun(),
            ]
            .into_iter()
            .zip([
                self.bounce as u8 as f32,
                f32::from(self.controlled),
                post as u8 as f32,
                f32::from(mirror.is_some()),
                mirror.map_or(0., |m| m.y),
                specular as u8 as f32,
            ]) {
                for a in [v.0, v.1, v.2, w] {
                    globals.extend(a.to_ne_bytes());
                }
            }
            let reach = (lens.eye - frame.focus).length();
            for a in [
                lens.focal,
                lens.aspect,
                Lens::NEAR,
                Lens::FAR,
                frame.seconds,
                frame.mode as u8 as f32,
                (reach - 19.).max(0.),
                41.,
            ] {
                globals.extend(a.to_ne_bytes());
            }
            lighting::extend(
                self.look,
                &mut globals,
                &self.lamps,
                frame.moving,
                anchor,
                self.levels,
            );
            globals
        };
        self.queue
            .write_buffer(&self.uniform, 0, &globals(frame.lens, post, specular));
        if let Some(m) = mirror {
            let lens = water::flip(frame.lens, m.y);
            self.queue
                .write_buffer(&m.uniform, 0, &globals(lens, Post::On, Reflections::Off));
        }
        let ui = (!frame.overlay.is_empty() && !lighting::get().clean)
            .then(|| vertex_buffer(&self.device, frame.overlay));
        let wind = self.air.update(
            &self.queue,
            self.look.wind,
            frame.seconds,
            frame.focus,
            &frame.moving.gusts,
        );
        let active = frame.mode == Mode::Colour
            && self.bounce != Bounce::Only
            && specular != Reflections::Only
            && !self.controlled
            && !frame.moving.sources.is_empty()
            && !crate::particles::get().emitters.is_empty();
        if active {
            self.particles.get_or_init(|| {
                crate::particles::gpu::Particles::new(
                    &self.device,
                    &self.shader,
                    &self.uniform,
                    &self.air,
                    self.scene_format,
                )
            });
        }
        if let Some(p) = self.particles.get() {
            p.prepare(&self.queue, &mut encoder, frame, active);
        }
        let actors =
            self.studio
                .apply(&self.device, &self.queue, &mut encoder, frame.moving, &wind)?;
        let depth = |view| RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(1.),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        };
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Sunlight"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(&self.shadow)),
                ..Default::default()
            });
            pass.set_pipeline(&self.sun_pipeline);
            pass.set_bind_group(0, &self.light, &[]);
            pass.set_vertex_buffer(0, self.world.slice(..));
            pass.draw(3..self.count, 0..1);
            for (buffer, count) in pages.near(frame.focus, 68.) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..count, 0..1);
            }
            pass.set_vertex_buffer(0, actors.buffer.slice(..));
            pass.draw(0..actors.count, 0..1);
            if let Some(g) = &grove {
                g.shadow(&mut pass);
            }
        }
        if self.bounce != Bounce::Off && frame.mode != Mode::Depth {
            self.field.update(
                &self.device,
                &mut encoder,
                &self.uniform,
                anchor,
                (&actors, &pages),
                [
                    self.passes,
                    self.levels,
                    u8::from(specular != Reflections::Off),
                ],
            );
        }
        if let Some(m) = mirror {
            m.draw(
                &mut encoder,
                &self.world,
                self.count,
                &actors,
                &pages,
                grove.as_deref(),
            );
        }
        let overlay = |pass: &mut RenderPass<'_>| {
            if let Some(ui) = &ui {
                pass.set_pipeline(&self.hud);
                pass.set_vertex_buffer(0, ui.slice(..));
                pass.draw(0..(frame.overlay.len() / 24) as u32, 0..1);
            }
        };
        {
            let (samples, resolve) = self
                .effects
                .as_ref()
                .map_or((&self.targets.msaa, target), |fx| {
                    (&fx.targets.samples, &fx.targets.scene)
                });
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Terrace"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: samples,
                    depth_slice: None,
                    resolve_target: Some(resolve),
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(depth(&self.targets.depth)),
                ..Default::default()
            });
            let bind_world = |pass: &mut RenderPass<'_>| {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.group, &[]);
                if let Some(m) = &self.mirror {
                    pass.set_bind_group(1, &m.targets.sample, &[]);
                }
            };
            bind_world(&mut pass);
            if let Some(cache) = &self.stream {
                cache
                    .borrow()
                    .draw(&self.world, &mut pass, self.indexed.as_ref());
                if self.indexed.is_some() {
                    bind_world(&mut pass);
                }
            } else {
                pass.set_vertex_buffer(0, self.world.slice(..));
                pass.draw(3..self.count, 0..1);
            }
            pages.draw(&mut pass, Some(frame.lens));
            pass.set_vertex_buffer(0, actors.buffer.slice(..));
            pass.draw(0..actors.count, 0..1);
            pass.set_vertex_buffer(0, self.world.slice(..));
            pass.draw(0..3, 0..1);
            if let Some(g) = &grove {
                g.view(&mut pass);
            }
            if let Some(p) = self.particles.get() {
                p.draw(&mut pass);
            }
            if self.effects.is_none() {
                overlay(&mut pass);
            }
        }
        if let Some(effects) = &self.effects {
            effects.filter(&mut encoder, post);
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Final lighting and interface"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.targets.msaa,
                    depth_slice: None,
                    resolve_target: Some(target),
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Discard,
                    },
                })],
                ..Default::default()
            });
            effects.composite(&mut pass);
            overlay(&mut pass);
        }
        Ok(encoder)
    }

    fn acquire(&self) -> Result<Option<SurfaceTexture>> {
        let (surface, config) = self.surface.as_ref().context("No surface")?;
        match surface.get_current_texture() {
            Ok(image) => Ok(Some(image)),
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                surface.configure(&self.device, config);
                Ok(None)
            }
            Err(SurfaceError::Timeout) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn present(&self, frame: &Frame<'_>) -> Result<bool> {
        self.present_with_detail(frame, false)
    }
    pub(crate) fn present_with_detail(&self, frame: &Frame<'_>, settle: bool) -> Result<bool> {
        let Some(image) = self.acquire()? else {
            return Ok(false);
        };
        let view = image.texture.create_view(&Default::default());
        self.queue
            .submit([self.draw(frame, &view, settle)?.finish()]);
        image.present();
        Ok(true)
    }

    pub fn benchmark_target(&self) -> TextureView {
        attachment(
            &self.device,
            self.targets.size,
            OFFSCREEN,
            1,
            TextureUsages::empty(),
        )
        .create_view(&Default::default())
    }
    pub fn render_and_wait(&self, frame: &Frame<'_>, target: &TextureView) -> Result<()> {
        self.profile(frame, target, false)
    }
    pub fn profile(&self, frame: &Frame<'_>, target: &TextureView, settle: bool) -> Result<()> {
        self.queue
            .submit([self.draw(frame, target, settle)?.finish()]);
        self.device.poll(PollType::Wait)?;
        Ok(())
    }
    pub fn pixels(&self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        ensure!(self.surface.is_none(), "Offscreen only");
        let size = self.targets.size;
        let image = attachment(&self.device, size, OFFSCREEN, 1, TextureUsages::COPY_SRC);
        let view = image.create_view(&Default::default());
        let encoder = self.draw(frame, &view, true)?;
        self.readback(&image, encoder)
    }
    fn readback(&self, image: &Texture, mut encoder: CommandEncoder) -> Result<Vec<u8>> {
        let size = image.size();
        let row = size.width * 4;
        ensure!(
            row.is_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT),
            "Unaligned readback"
        );
        let buffer = self.device.create_buffer(&BufferDescriptor {
            label: Some("Frame capture"),
            size: u64::from(row) * u64::from(size.height),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            image.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(PollType::Wait)?;
        rx.recv()??;
        let bytes = buffer.slice(..).get_mapped_range().to_vec();
        buffer.unmap();
        Ok(bytes)
    }
}

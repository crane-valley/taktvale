//! Offscreen controls for the current viewer. No presentation or automatic backend selection.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, sync::mpsc};
use taktvale_forest_compat::{
    self as compat, Probe,
    archive::Pack,
    coverage::{self, Masks},
    fetch::{self, Draw},
    gradient,
    texture::{self, Format, Readback},
};
use wgpu::{util::DeviceExt, *};

#[path = "../../../viewer/src/expedition/gpu/backend.rs"]
mod backend;
#[path = "filter.rs"]
mod filter;
#[path = "raster.rs"]
mod raster;

struct Reference {
    coverage: Option<Masks>,
    device: Device,
    queue: Queue,
    samples: ComputePipeline,
    fetch: RenderPipeline,
}

pub fn run(pack: &Pack, dxc: Option<&Path>) -> Result<Value> {
    Ok(capture(pack, selection(dxc)?)?.0)
}

pub fn compare(pack: &Pack, dxc: &Path) -> Result<Value> {
    let direct = selection(Some(dxc))?;
    let vk = capture(pack, backend::Selection::Vulkan)?;
    let dx = capture(pack, direct)?;
    let mut report = differences(&vk, &dx)?;
    report["version"] = json!(1);
    report["vulkan"] = vk.0;
    report["dx12"] = dx.0;
    Ok(report)
}

#[cfg(all(
    windows,
    target_arch = "x86_64",
    feature = "native-probe",
    feature = "dx12-reference"
))]
pub fn compare_all(pack: &Pack, dxc: &Path) -> Result<Value> {
    let direct = selection(Some(dxc))?;
    let vk = capture(pack, backend::Selection::Vulkan)?;
    let dx = capture(pack, direct)?;
    let native = crate::native::capture(pack, false)?;
    check_compiler(&dx.0, &native.0)?;
    Ok(json!({
        "version":1,
        "vulkan_to_dx12":differences(&vk, &dx)?,
        "dx12_to_native":differences(&dx, &native)?,
        "vulkan_to_native":differences(&vk, &native)?,
        "vulkan":vk.0, "dx12":dx.0, "native":native.0,
    }))
}

#[cfg(all(
    windows,
    target_arch = "x86_64",
    feature = "native-probe",
    feature = "dx12-reference"
))]
fn check_compiler(dx: &Value, native: &Value) -> Result<()> {
    let reference = &dx["adapter"]["compiler"];
    let driver = &dx["adapter"]["driver"];
    ensure!(
        driver.as_str().is_some_and(|v| !v.is_empty())
            && driver == &native["adapter"]["driver_version"],
        "Different or missing D3D12 driver"
    );
    for name in ["fetch", "sample", "gradient", "coverage"] {
        let shader = &native["compiler"][name];
        let toolchain = &shader["toolchain"];
        ensure!(
            reference["frontend_version"].is_string()
                && reference["sdk_version"].is_string()
                && shader["naga"] == reference["frontend_version"]
                && toolchain["sdk_version"] == reference["sdk_version"],
            "Different translation or SDK versions for {name}"
        );
        let libraries = toolchain["libraries"]
            .as_array()
            .context("Missing compiler libraries")?;
        for (library, key) in [
            ("dxcompiler.dll", "dxcompiler_sha256"),
            ("dxil.dll", "sdk_dxil_sha256"),
        ] {
            let dll = libraries
                .iter()
                .find(|lib| lib["name"] == library)
                .with_context(|| format!("Missing {library} identity"))?;
            ensure!(
                dll["sha256"].is_string() && dll["sha256"] == reference[key],
                "Different {library} for {name}"
            );
        }
    }
    Ok(())
}

type Capture = (Value, Masks, gradient::Samples);

fn differences((base, a, ga): &Capture, (other, b, gb): &Capture) -> Result<Value> {
    ensure!(
        base["pack"] == other["pack"] && base["probes_sha256"] == other["probes_sha256"],
        "Different pack or probes"
    );
    for field in ["vendor", "device", "name"] {
        ensure!(
            base["adapter"][field] == other["adapter"][field],
            "Different adapter {field}"
        );
    }
    let base_resources = base["textures"]
        .as_array()
        .context("Missing base textures")?;
    let other_resources = other["textures"]
        .as_array()
        .context("Missing other textures")?;
    ensure!(
        base_resources.len() == other_resources.len(),
        "Different resource counts"
    );
    let mut sampled_differences = Vec::new();
    for (left, right) in base_resources.iter().zip(other_resources) {
        ensure!(
            left["resource"] == right["resource"]
                && left["format"] == right["format"]
                && left["sha256"] == right["sha256"],
            "Different texture inputs"
        );
        if left["typed_sha256"] != right["typed_sha256"] {
            sampled_differences.push(json!({"resource":left["resource"],"format":left["format"]}));
        }
    }
    Ok(json!({"typed_differences":sampled_differences,
        "gradient_difference":ga.differences(gb),"coverage_difference":a.differences(b)}))
}

fn selection(dxc: Option<&Path>) -> Result<backend::Selection> {
    match dxc {
        None => backend::Selection::parse(Some("vulkan"), None),
        Some(path) => backend::Selection::parse(
            Some("dx12"),
            Some(path.to_str().context("Non-Unicode DXC path")?),
        ),
    }
}

fn capture(pack: &Pack, path: backend::Selection) -> Result<Capture> {
    let (requested, desc) = path.descriptor();
    let compiler = path.compiler();
    let instance = Instance::new(&desc);
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .with_context(|| format!("No {requested:?} adapter"))?;
    let info = adapter.get_info();
    ensure!(info.backend == requested, "Unexpected adapter backend");
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::TEXTURE_COMPRESSION_BC,
        ..Default::default()
    }))?;
    device.push_error_scope(ErrorFilter::Validation);
    let samples = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("Typed texture loads"),
        layout: None,
        module: &device.create_shader_module(ShaderModuleDescriptor {
            label: Some("sample.wgsl"),
            source: ShaderSource::Wgsl(texture::SHADER.into()),
        }),
        entry_point: Some("sample_view"),
        compilation_options: Default::default(),
        cache: None,
    });
    let fetch = fetch_pipeline(&device);
    if let Some(e) = pollster::block_on(device.pop_error_scope()) {
        return Err(e.into());
    }
    let mut gpu = Reference {
        coverage: None,
        device,
        queue,
        samples,
        fetch,
    };
    gpu.device.push_error_scope(ErrorFilter::Validation);
    let outcome = compat::run(pack, Some(&mut gpu)).and_then(|r| Ok((r, gpu.gradients()?)));
    if let Some(e) = pollster::block_on(gpu.device.pop_error_scope()) {
        return Err(e.into());
    }
    let (mut result, gradients) = outcome?;
    result["gradients"] = gradients.summary();
    let masks = gpu.coverage.context("Missing coverage control")?;
    result["coverage_4x"] = masks.summary().clone();
    result["wgpu"] = json!({"version":backend::WGPU_VERSION,"hal":backend::HAL_VERSION,"flags":desc.flags.bits()});
    result["probes_sha256"] = json!({
        "fetch":crate::capture::digest(fetch::SHADER.as_bytes()),
        "sample":crate::capture::digest(texture::SHADER.as_bytes()),
        "coverage":crate::capture::digest(coverage::SHADER.as_bytes()),
        "gradient":crate::capture::digest(gradient::SHADER.as_bytes()),
    });
    result["adapter"] = json!({"name":info.name,"backend":format!("{:?}",info.backend),
        "type":format!("{:?}",info.device_type),"vendor":info.vendor,"device":info.device,
        "driver":info.driver,"driver_info":info.driver_info,"compiler":compiler});
    Ok((result, masks, gradients))
}

fn fetch_pipeline(device: &Device) -> RenderPipeline {
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("fetch.wgsl"),
        source: ShaderSource::Wgsl(fetch::SHADER.into()),
    });
    let vertex = vertex_attr_array![
        0 => Float32x3, 1 => Snorm8x4, 2 => Snorm8x4, 3 => Float32x2, 4 => Snorm16x4
    ];
    let instance =
        vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("Fir Creek vertex fetch"),
        layout: None,
        vertex: VertexState {
            module: &module,
            entry_point: Some("fetch"),
            compilation_options: Default::default(),
            buffers: &[
                VertexBufferLayout {
                    array_stride: compat::archive::STRIDE as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex,
                },
                VertexBufferLayout {
                    array_stride: 64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &instance,
                },
            ],
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::PointList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some("capture"),
            targets: &[Some(TextureFormat::Rgba32Uint.into())],
            compilation_options: Default::default(),
        }),
        multiview: None,
        cache: None,
    })
}

impl Reference {
    fn tile(&self, anisotropy_clamp: u16) -> Sampler {
        self.device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            anisotropy_clamp,
            ..Default::default()
        })
    }

    fn staging(&self, size: u64) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: Some("Probe readback"),
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }

    fn read(&self, cmd: CommandEncoder, output: Buffer) -> Result<Vec<u8>> {
        let submitted = self.queue.submit([cmd.finish()]);
        let (tx, rx) = mpsc::channel();
        output.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(PollType::wait_for(submitted))?;
        rx.recv()??;
        let data = output.slice(..).get_mapped_range().to_vec();
        output.unmap();
        Ok(data)
    }
}
impl Probe for Reference {
    fn draw(&mut self, input: &Draw<'_>) -> Result<Vec<u8>> {
        let size = Extent3d {
            width: fetch::WIDTH,
            height: input.height,
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&TextureDescriptor {
            label: Some("Fetched attributes"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Uint,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let init = |contents: &[u8], usage| {
            self.device.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };
        let page = init(input.page, BufferUsages::VERTEX | BufferUsages::INDEX);
        let instances = init(&input.instances, BufferUsages::VERTEX);
        let extent = [size.width as f32, size.height as f32, 0., 0.].map(f32::to_le_bytes);
        let uniform = init(extent.as_flattened(), BufferUsages::UNIFORM);
        let group = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.fetch.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let mut cmd = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some("Indexed fetch"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target.create_view(&Default::default()),
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.fetch);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, page.slice(input.vertices.clone()));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.set_index_buffer(page.slice(input.indices.clone()), IndexFormat::Uint32);
            let count = (input.indices.end - input.indices.start) / 4;
            pass.draw_indexed(0..u32::try_from(count)?, 0, 1..4);
        }
        let pitch = size.width * 16;
        let output = self.staging(u64::from(pitch) * u64::from(size.height));
        cmd.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &output,
                layout: TexelCopyBufferLayout {
                    bytes_per_row: Some(pitch),
                    ..Default::default()
                },
            },
            size,
        );
        self.read(cmd, output)
    }

    fn texture(&mut self, input: &texture::Texture<'_>) -> Result<Readback> {
        let layers = input.layers.len() as u32;
        let format = match input.format {
            Format::Bc3Srgb => TextureFormat::Bc3RgbaUnormSrgb,
            Format::Bc5 => TextureFormat::Bc5RgUnorm,
            Format::Bc3 => TextureFormat::Bc3RgbaUnorm,
            Format::Rgb9e5 => TextureFormat::Rgb9e5Ufloat,
        };
        let tex = self.device.create_texture(&TextureDescriptor {
            label: Some(input.name),
            size: Extent3d {
                width: input.width,
                height: input.height,
                depth_or_array_layers: layers,
            },
            dimension: TextureDimension::D2,
            format,
            mip_level_count: input.mips,
            sample_count: 1,
            usage: TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST
                | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sample_bytes = u64::from(layers * input.mips) * texture::SAMPLES as u64 * 16;
        let samples = self.device.create_buffer(&BufferDescriptor {
            label: Some("Typed sample values"),
            size: sample_bytes,
            usage: BufferUsages::COPY_SRC | BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let view = tex.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let group = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.samples.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: samples.as_entire_binding(),
                },
            ],
        });
        let mut cmd = self.device.create_command_encoder(&Default::default());
        let mut copies = Vec::new();
        let mut total = sample_bytes;
        for level in input.levels() {
            let src = TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level.mip,
                origin: Origin3d {
                    x: 0,
                    y: 0,
                    z: level.layer,
                },
                aspect: TextureAspect::All,
            };
            let size = Extent3d {
                width: level.width,
                height: level.height,
                depth_or_array_layers: 1,
            };
            self.queue.write_texture(
                src,
                level.bytes,
                TexelCopyBufferLayout {
                    bytes_per_row: Some(level.row_bytes),
                    ..Default::default()
                },
                size,
            );
            let rows = level.bytes.len() as u64 / u64::from(level.row_bytes);
            let pitch = level
                .row_bytes
                .next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
            copies.push((src, size, total, pitch, rows, level.row_bytes));
            total += rows * u64::from(pitch);
        }
        let output = self.staging(total);
        {
            let mut pass = cmd.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.samples);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(input.mips, layers, 1);
        }
        cmd.copy_buffer_to_buffer(&samples, 0, &output, 0, sample_bytes);
        for &(src, size, offset, pitch, _, _) in &copies {
            cmd.copy_texture_to_buffer(
                src,
                TexelCopyBufferInfo {
                    buffer: &output,
                    layout: TexelCopyBufferLayout {
                        offset,
                        bytes_per_row: Some(pitch),
                        rows_per_image: None,
                    },
                },
                size,
            );
        }
        let mapped = self.read(cmd, output)?;
        if input.name == "sprays/full" && input.format == Format::Bc3Srgb {
            self.coverage = Some(self.coverage(&view)?);
        }
        let samples = mapped[..sample_bytes as usize]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|s| {
                let words = s.as_chunks::<4>().0;
                std::array::from_fn(|i| f32::from_le_bytes(words[i]))
            })
            .collect();
        let mut bytes = Vec::with_capacity(input.layers.iter().map(|l| l.len()).sum());
        for (_, _, offset, pitch, rows, used) in copies {
            for r in 0..rows {
                let i = (offset + r * u64::from(pitch)) as usize;
                bytes.extend_from_slice(&mapped[i..i + used as usize]);
            }
        }
        Ok(Readback { bytes, samples })
    }
}

#[cfg(all(
    test,
    windows,
    target_arch = "x86_64",
    feature = "native-probe",
    feature = "dx12-reference"
))]
#[test]
fn paired_direct_runs_require_matching_compilers_and_drivers() {
    let dxc = "d".repeat(64);
    let dxil = "e".repeat(64);
    let mut dx = json!({"adapter":{"driver":"1","compiler":{
        "frontend_version":"26.0.0","sdk_version":"10","dxcompiler_sha256":dxc,
        "sdk_dxil_sha256":dxil
    }}});
    let mut native = json!({"adapter":{"driver_version":"1"},"compiler":{}});
    for name in ["fetch", "sample", "gradient", "coverage"] {
        native["compiler"][name] = json!({"naga":"26.0.0","toolchain":{
            "sdk_version":"10","libraries":[{"name":"dxil.dll","sha256":dxil},
                                            {"name":"dxcompiler.dll","sha256":dxc}]
        }});
    }
    check_compiler(&dx, &native).unwrap();
    for path in [
        "/adapter/driver_version",
        "/compiler/fetch/naga",
        "/compiler/gradient/toolchain/libraries/0/sha256",
        "/compiler/sample/toolchain/libraries/1/sha256",
        "/compiler/coverage/toolchain/sdk_version",
    ] {
        let mut altered = native.clone();
        *altered.pointer_mut(path).unwrap() = Value::Null;
        assert!(check_compiler(&dx, &altered).is_err(), "{path}");
    }
    dx["adapter"]["driver"] = json!("2");
    assert!(check_compiler(&dx, &native).is_err());
}

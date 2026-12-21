use crate::{DEPTH_BYTES, DIM, ResultFrame, backend, forest_pack, shader_sources, workload};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{borrow::Cow, sync::mpsc, time::Duration};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

pub(super) struct Reference {
    device: Device,
    queue: Queue,
    pipeline: RenderPipeline,
    pub metadata: Value,
}

impl Reference {
    pub fn open(
        name: &str,
        dxc: Option<&str>,
        debug: bool,
        native_debug_enabled: bool,
    ) -> Result<Self> {
        #[cfg(feature = "fir-creek")]
        let (expected, mut desc, compiler) = {
            let selection = backend::Selection::parse(Some(name), dxc)?;
            let (expected, desc) = selection.descriptor();
            (expected, desc, selection.compiler())
        };
        #[cfg(not(feature = "fir-creek"))]
        let (expected, mut desc, compiler) = {
            ensure!(
                name == "vulkan" && dxc.is_none(),
                "wgpu DX12 requires --features fir-creek,dx12-reference"
            );
            (Backend::Vulkan, backend::vulkan(), Value::Null)
        };

        // In a combined run the native runtime has already enabled D3D12 debug.
        // Setting VALIDATION again in the DX12 wgpu instance can remove that device.
        desc.flags.remove(
            InstanceFlags::DEBUG | InstanceFlags::VALIDATION | InstanceFlags::GPU_BASED_VALIDATION,
        );
        if debug && !(expected == Backend::Dx12 && native_debug_enabled) {
            desc.flags
                .insert(InstanceFlags::DEBUG | InstanceFlags::VALIDATION);
        }
        let flags = format!("{:?}", desc.flags);
        let instance = Instance::new(&desc);
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("Requesting the selected wgpu adapter")?;
        let info = adapter.get_info();
        ensure!(
            info.backend == expected && info.device_type != DeviceType::Cpu,
            "Unexpected wgpu adapter {:?}, expected {:?} hardware",
            info,
            expected
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("forest-shadow"),
            required_features: Features::TEXTURE_COMPRESSION_BC | Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .context("Requesting wgpu BC texture and timestamp support")?;
        device.push_error_scope(ErrorFilter::Validation);
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("woodland"),
            source: ShaderSource::Wgsl(Cow::Borrowed(shader_sources::SOURCE)),
        });
        let attributes =
            vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Snorm8x4,3=>Float32x2,4=>Snorm16x4];
        let instances = vertex_attr_array![5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("forest-shadow-layout"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("model"),
                compilation_options: Default::default(),
                buffers: &[
                    VertexBufferLayout {
                        array_stride: forest_pack::STRIDE as u64,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &attributes,
                    },
                    VertexBufferLayout {
                        array_stride: workload::INSTANCE_BYTES as u64,
                        step_mode: VertexStepMode::Instance,
                        attributes: &instances,
                    },
                ],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("occlude"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            primitive: PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: DepthBiasState {
                    constant: 2,
                    slope_scale: 1.7,
                    clamp: 0.0,
                },
            }),
            multisample: MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        check_scope(&device, "Creating forest shadow pipeline")?;
        let metadata = json!({
            "implementation":"wgpu","adapter":{"backend":format!("{:?}",info.backend),
                "name":info.name,"vendor":info.vendor,"device":info.device,"driver":info.driver,"driver_info":info.driver_info,
                "device_type":format!("{:?}",info.device_type)},
            "compiler":compiler,"instance_flags":flags,
            "d3d12_layer_enabled_by_native":expected == Backend::Dx12 && native_debug_enabled,
            "gpu_timestamp_period_ns":queue.get_timestamp_period(),
        });
        #[cfg(feature = "fir-creek")]
        let metadata = {
            let mut metadata = metadata;
            metadata["wgpu_version"] = json!(backend::WGPU_VERSION);
            metadata["hal_version"] = json!(backend::HAL_VERSION);
            metadata
        };
        Ok(Self {
            device,
            queue,
            pipeline,
            metadata,
        })
    }

    pub fn draw(&self, input: &workload::Input<'_>) -> Result<ResultFrame> {
        let device = &self.device;
        let queue = &self.queue;
        device.push_error_scope(ErrorFilter::Validation);
        let buffer = |label, data, usage| {
            device.create_buffer_init(&BufferInitDescriptor {
                label: Some(label),
                contents: data,
                usage,
            })
        };
        let vertex = buffer("forest-vertices", input.vertices, BufferUsages::VERTEX);
        let indices = buffer("forest-indices", input.indices, BufferUsages::INDEX);
        let instances = buffer("forest-instances", input.instances, BufferUsages::VERTEX);
        let camera = buffer("forest-camera", input.camera, BufferUsages::UNIFORM);
        let mut flags = [0; 16];
        flags[..4].copy_from_slice(&1.0f32.to_le_bytes());
        let flags = buffer("forest-material-flags", &flags, BufferUsages::UNIFORM);
        let uploaded = |label, size, mip_level_count, dimension, format| {
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count,
                sample_count: 1,
                dimension,
                format,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let colour = uploaded(
            "forest-bc3",
            extent(input.side, input.side, 1),
            input.mips,
            TextureDimension::D2,
            TextureFormat::Bc3RgbaUnormSrgb,
        );
        let mut offset = 0;
        for mip in 0..input.mips {
            let side = input.side >> mip;
            let level_len = (side * side) as usize;
            queue.write_texture(
                texture_copy(&colour, mip, TextureAspect::All),
                &input.colour[offset..offset + level_len],
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: None,
                },
                extent(side, side, 1),
            );
            offset += level_len;
        }
        let [x, y, z] = workload::WIND_SIZE;
        let wind = uploaded(
            "forest-wind",
            extent(x, y, z),
            1,
            TextureDimension::D3,
            TextureFormat::Rgba8Snorm,
        );
        queue.write_texture(
            texture_copy(&wind, 0, TextureAspect::All),
            input.wind,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(x * 4),
                rows_per_image: Some(y),
            },
            extent(x, y, z),
        );
        let tree_view = colour.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let wind_view = wind.create_view(&TextureViewDescriptor::default());
        let sampler = |mode, anisotropy| {
            device.create_sampler(&SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                mipmap_filter: FilterMode::Linear,
                anisotropy_clamp: anisotropy,
                ..Default::default()
            })
        };
        let tile = sampler(AddressMode::Repeat, input.anisotropy as u16);
        let wind_sampler = sampler(AddressMode::ClampToEdge, 1);
        let bind = |index, entries: &[BindGroupEntry<'_>]| {
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(index),
                entries,
            })
        };
        let global = bind(
            0,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&tile),
                },
                BindGroupEntry {
                    binding: 25,
                    resource: BindingResource::TextureView(&wind_view),
                },
                BindGroupEntry {
                    binding: 26,
                    resource: BindingResource::Sampler(&wind_sampler),
                },
            ],
        );
        let material = bind(
            1,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&tree_view),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: flags.as_entire_binding(),
                },
            ],
        );

        let size = extent(DIM, DIM, 1);
        let depth = device.create_texture(&TextureDescriptor {
            label: Some("forest-d32"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = depth.create_view(&TextureViewDescriptor::default());
        let desc = |label, size, usage| BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        };
        let queries = device.create_query_set(&QuerySetDescriptor {
            label: Some("forest-pass-timestamps"),
            ty: QueryType::Timestamp,
            count: 2,
        });
        let resolved = device.create_buffer(&desc(
            "forest-timestamp-resolve",
            16,
            BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
        ));
        let mapped = device.create_buffer(&desc(
            "forest-depth-and-timestamps",
            DEPTH_BYTES as u64 + 16,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ));
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("forest-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &view,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.0),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: Some(RenderPassTimestampWrites {
                    query_set: &queries,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &global, &[]);
            pass.set_bind_group(1, &material, &[]);
            pass.set_vertex_buffer(0, vertex.slice(..));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.set_index_buffer(indices.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(
                0..(input.indices.len() / 4) as u32,
                0,
                workload::FIRST_INSTANCE..workload::FIRST_INSTANCE + 1,
            );
        }
        encoder.resolve_query_set(&queries, 0..2, &resolved, 0);
        encoder.copy_buffer_to_buffer(&resolved, 0, &mapped, DEPTH_BYTES as u64, 16);
        encoder.copy_texture_to_buffer(
            texture_copy(&depth, 0, TextureAspect::DepthOnly),
            TexelCopyBufferInfo {
                buffer: &mapped,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(DIM * 4),
                    rows_per_image: None,
                },
            },
            size,
        );
        let submission = queue.submit([encoder.finish()]);
        check_scope(device, "Recording and submitting forest shadow copy")?;
        let slice = mapped.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device
            .poll(PollType::wait_for(submission))
            .context("Waiting for the shadow submission")?;
        rx.recv_timeout(Duration::from_secs(5))
            .context("Receiving the shadow readback")??;
        let result = {
            let data = slice.get_mapped_range();
            let start = u64::from_le_bytes(data[DEPTH_BYTES..DEPTH_BYTES + 8].try_into()?);
            let end = u64::from_le_bytes(data[DEPTH_BYTES + 8..].try_into()?);
            let ticks = end
                .checked_sub(start)
                .filter(|ticks| *ticks != 0)
                .context("Invalid shadow GPU timestamp interval")?;
            let gpu_ns = (ticks as f64 * f64::from(queue.get_timestamp_period())).round() as u64;
            ResultFrame {
                depth: data[..DEPTH_BYTES].to_vec(),
                gpu_ns,
                warnings: None,
            }
        };
        mapped.unmap();
        Ok(result)
    }
}

fn check_scope(device: &Device, detail: &str) -> Result<()> {
    if let Some(error) = pollster::block_on(device.pop_error_scope()) {
        anyhow::bail!("{detail}: {error}");
    }
    Ok(())
}

fn extent(width: u32, height: u32, depth_or_array_layers: u32) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers,
    }
}

fn texture_copy(
    texture: &Texture,
    mip_level: u32,
    aspect: TextureAspect,
) -> TexelCopyTextureInfo<'_> {
    TexelCopyTextureInfo {
        texture,
        mip_level,
        origin: Origin3d::ZERO,
        aspect,
    }
}

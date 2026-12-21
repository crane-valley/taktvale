use super::*;
use crate::{
    gpu, lighting,
    math::X,
    wind::{Gust, Weather, gpu::Air},
};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

const MEASURE: &str = r#"
@group(1) @binding(6) var<storage,read_write> deviations:array<vec4f>;
@compute @workgroup_size(64)
fn test_limbs(@builtin(global_invocation_id) id:vec3u){
    let slot=id.x+1u;
    if slot>=arrayLength(&tree_joints){return;}
    let placement=plantings[id.x];
    let joint=tree_joints[slot];
    let tip=joint.base+joint.direction/joint.inv_len;
    let kind=11.+f32(slot)/512.;
    let base_point=placement.root.xyz+oriented(joint.base,placement);
    let tip_point=placement.root.xyz+oriented(tip,placement);
    let a=plant_position(Vertex(joint.base,vec3f(1.),vec3f(1.),kind),placement);
    let b=plant_position(Vertex(tip,vec3f(1.),vec3f(1.),kind),placement);
    let error=abs(distance(a,b)-distance(base_point,tip_point));
    deviations[id.x]=vec4f(distance(a,base_point),error,distance(b,tip_point),placement.axis.z);
}
"#;

pub(super) async fn check(profile: &Profile) -> Result<()> {
    let lib = profile.check_budget()?;
    let mut rows = vec![];
    for index in [0, 1] {
        for f in [Form::Fir, Form::Maple] {
            let s = profile.species(f);
            let h = 6.3 * s.scale();
            let plant = Plant::new(
                f,
                V::default(),
                h,
                h * 0.85,
                if index == 0 { 0.36 } else { -0.36 },
                0xffffff,
            );
            rows.extend(std::iter::repeat_n(
                plant.packed(),
                s.levels as usize * s.spokes as usize - s.pruned.len(),
            ));
        }
    }
    ensure!(
        rows.len() + 1 == lib.joints.len(),
        "Missing joint placement"
    );
    let adapter = Instance::new(&InstanceDescriptor::from_env_or_default())
        .request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    let (device, queue) = adapter.request_device(&DeviceDescriptor::default()).await?;
    let air = Air::new(&device);
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("Measure branch displacement"),
        source: ShaderSource::Wgsl(format!("{}\n{MEASURE}", gpu::SOURCE).into()),
    });
    let compute = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("Measure branch displacement"),
        module: &module,
        entry_point: Some("test_limbs"),
        layout: None,
        compilation_options: Default::default(),
        cache: None,
    });
    let store = |contents: &[u8]| {
        device.create_buffer_init(&BufferInitDescriptor {
            label: None,
            contents,
            usage: BufferUsages::STORAGE,
        })
    };
    let plants = store(rows.as_flattened());
    let joints = store(lib.joints.as_flattened());
    let allocate = |size, usage| {
        device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let size = rows.len() as u64 * 16;
    let globals = allocate(lighting::BYTES, BufferUsages::UNIFORM);
    let dev = allocate(size, BufferUsages::STORAGE | BufferUsages::COPY_SRC);
    let staging = allocate(size, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    let bindings = |i, entries: &[BindGroupEntry<'_>]| {
        device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &compute.get_bind_group_layout(i),
            entries,
        })
    };
    let scene = bindings(
        0,
        &[
            BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            air.map(),
            air.filter(),
        ],
    );
    let forest = bindings(
        1,
        &[
            BindGroupEntry {
                binding: 1,
                resource: plants.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 3,
                resource: joints.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 6,
                resource: dev.as_entire_binding(),
            },
        ],
    );
    let mut reports = vec![];
    let mut still = None;
    for weather in ["calm", "gale", "combat", "calm"] {
        let gust = [Gust::jet("blade", Y * 2., X, 3.6, 13.)];
        air.update(
            &queue,
            Weather::read(weather)?,
            1.25,
            V::default(),
            if weather == "combat" { &gust } else { &[] },
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&compute);
            pass.set_bind_group(0, &scene, &[]);
            pass.set_bind_group(1, &forest, &[]);
            pass.dispatch_workgroups((rows.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&dev, 0, &staging, 0, size);
        queue.submit([encoder.finish()]);
        let region = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        region.map_async(MapMode::Read, move |v| {
            let _ = tx.send(v);
        });
        device.poll(PollType::Wait)?;
        rx.recv()??;
        let data = region.get_mapped_range().to_vec();
        staging.unmap();
        let mut errors = [0f32; 3];
        let mut moved = 0;
        for row in data.as_chunks::<16>().0 {
            let [pivot, span, tip, gain] =
                [0, 4, 8, 12].map(|i| f32::from_ne_bytes(row[i..i + 4].try_into().unwrap()));
            for (max, v) in errors.iter_mut().zip([pivot, span, tip]) {
                ensure!(v.is_finite(), "Non-finite deformation");
                *max = max.max(v);
            }
            if gain == 0. || weather == "calm" {
                ensure!(tip < 1e-5, "Rigid branch moved");
            }
            if tip > 1e-5 {
                moved += 1;
            }
        }
        ensure!(
            errors[0] < 1e-5 && errors[1] < 1e-5,
            "A branch detached or changed length"
        );
        if weather == "gale"
            && rows
                .iter()
                .any(|b| f32::from_ne_bytes(b[24..28].try_into().unwrap()) > 0.001)
        {
            ensure!(moved > 0, "Wind did not reach branches");
        }
        if weather == "calm" {
            if let Some(a) = &still {
                ensure!(a == &data, "Wind did not return to rest");
            }
            still = Some(data);
        }
        reports.push(json!({"weather":weather,"moved":moved,"max_base_error_m":errors[0],"max_span_error_m":errors[1],"max_tip_motion_m":errors[2]}));
    }
    println!(
        "{}",
        json!({"adapter":adapter.get_info().name,"profile":profile.summary(),"library":lib.stats(),"branches":rows.len(),"runs":reports})
    );
    Ok(())
}

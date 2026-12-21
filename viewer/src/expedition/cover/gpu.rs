use super::{
    BUDGET, Recipe,
    faces::{self, FACE, Faces, LIMIT},
};
use crate::{
    gpu::Frame,
    math::{V, Y},
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

mod probe;
pub use probe::check;
const SETTINGS: usize = 176;
const SPROUT: usize = 32;
const INDIRECT: usize = 32;
pub(crate) const KERNEL: &str = include_str!("scatter.wgsl");

fn shape(lean: bool) -> Vec<u8> {
    let mut mesh = Mesh::default();
    let count = if lean { 3 } else { 6 };
    for i in 0..count {
        let (x, z) = (i as f32 * 2.39996).sin_cos();
        let out = V(x, 0., z);
        let side = out.cross(Y);
        let h = [1., 0.74, 0.68, 0.86, 0.59, 0.81][i];
        let reach = 0.12 + 0.057 * i as f32;
        let start = out * (0.018 * i as f32) - Y * 0.032;
        let base = [start - side * 0.064, start + side * 0.064];
        let knee = out * (reach * 0.42) + Y * (h * 0.56);
        let mid = [knee - side * 0.045, knee + side * 0.045];
        let tip = out * reach + Y * h + side * (0.177 - reach * 0.4);
        let mut push = |p: V, u: f32| {
            let c = V(0.46, 0.53, 0.57).blend(V(1.17, 1.12, 0.89), u);
            mesh.vertex(p, out, c, u);
        };
        if lean {
            push(base[0], 0.);
            push(base[1], 0.);
            push(tip, 1.);
        } else {
            for (p, u) in [
                (base[0], 0.),
                (base[1], 0.),
                (mid[0], 0.56),
                (mid[0], 0.56),
                (base[1], 0.),
                (mid[1], 0.56),
                (mid[0], 0.56),
                (mid[1], 0.56),
                (tip, 1.),
            ] {
                push(p, u);
            }
        }
    }
    let mut pad = Mesh::default();
    let clumps = if lean { 1 } else { 3 };
    for i in 0..clumps {
        let (x, z) = (i as f32 * 2.4).sin_cos();
        let centre = if lean {
            V::default()
        } else {
            V(x, 0., z) * 0.48
        };
        let radius = [0.98, 0.83, 0.76][i];
        let h = [0.35, 0.29, 0.26][i];
        let apex = centre + Y * h;
        let sides = if lean { 3 } else { 5 };
        let spoke = |j: usize| {
            let (x, z) = (std::f32::consts::TAU * (j % sides) as f32 / sides as f32
                + 0.61 * i as f32)
                .sin_cos();
            V(x, 0., z)
        };
        for j in 0..sides {
            pad.vertex(apex, Y, V(1.18, 1.09, 0.92), 0.12);
            for axis in [spoke(j), spoke(j + 1)] {
                pad.vertex(
                    centre + axis * radius - Y * 0.05,
                    axis + Y * 0.61,
                    V(0.48, 0.56, 0.76),
                    0.,
                );
            }
        }
        if !lean {
            let vein = V(x, 0., z);
            let side = vein.cross(Y);
            for sign in [-1., 1.] {
                pad.vertex(
                    apex + side * (0.054 * sign) - Y * 0.09,
                    vein,
                    V(0.68, 0.81, 0.75),
                    0.12,
                );
            }
            pad.vertex(
                apex + vein * 0.23 + Y * (0.42 - 0.07 * i as f32),
                vein,
                V(1.76, 1.16, 0.62),
                1.,
            );
        }
    }
    assert_eq!(mesh.data.len(), pad.data.len());
    let mut data = Vec::with_capacity(mesh.data.len() * 2);
    for (blade, tuft) in mesh
        .data
        .as_chunks::<40>()
        .0
        .iter()
        .zip(pad.data.as_chunks::<40>().0)
    {
        data.extend_from_slice(blade);
        data.extend_from_slice(tuft);
    }
    data
}
fn settings(r: &Recipe, faces: &Faces, lean: bool, vertices: u32, capacity: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(SETTINGS);
    data.extend_from_slice(
        [faces.data.len() as u32, capacity, vertices, r.seed]
            .map(u32::to_ne_bytes)
            .as_flattened(),
    );
    let weight = if lean { 0.46 } else { 1. };
    for l in [&r.grass, &r.moss] {
        let [a, b] = l.colours();
        for v in [
            [
                l.terrain_per_m2 * weight,
                l.mesh_per_m2 * weight,
                l.threshold,
                l.min_up,
            ],
            [l.height_m[0], l.height_m[1], l.wet_bias, l.wind],
            [a.0, a.1, a.2, 1. / l.patch_m as f32],
            [b.0, b.1, b.2, 0.],
        ] {
            data.extend_from_slice(v.map(f32::to_ne_bytes).as_flattened());
        }
        data.extend_from_slice(
            faces
                .origin
                .map(|v| v.div_euclid(l.patch_m).to_ne_bytes())
                .as_flattened(),
        );
        data.extend_from_slice(
            faces
                .origin
                .map(|v| (v.rem_euclid(l.patch_m) as f32).to_ne_bytes())
                .as_flattened(),
        );
    }
    assert_eq!(data.len(), SETTINGS);
    data
}

struct Stage {
    pipeline: ComputePipeline,
    group: BindGroup,
}
struct Scatter {
    source: Buffer,
    marks: Buffer,
    settings: Buffer,
    roots: Buffer,
    counts: Buffer,
    stages: [Stage; 3],
    capacity: u32,
}
impl Scatter {
    fn new(device: &Device, capacity: u32, readable: bool) -> Self {
        let allocate = |size: usize, usage: BufferUsages, label| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let settings = allocate(
            SETTINGS,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            "Cover profile",
        );
        let source = allocate(
            LIMIT * FACE,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
            "Nearby surface triangles",
        );
        let marks = allocate(
            LIMIT * 8,
            BufferUsages::STORAGE,
            "Coverage masks and offsets",
        );
        let usage = BufferUsages::STORAGE
            | if readable {
                BufferUsages::COPY_SRC
            } else {
                BufferUsages::empty()
            };
        let counts = allocate(
            INDIRECT,
            usage | BufferUsages::INDIRECT,
            "Indirect ground cover count",
        );
        let roots = allocate(capacity as usize * SPROUT, usage, "Grass and moss");
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Cover scattering"),
            source: ShaderSource::Wgsl(KERNEL.into()),
        });
        let inputs = [&settings, &source, &marks, &roots, &counts];
        let stage = |name: &str, slots: &[u32]| {
            let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            });
            let entries = slots
                .iter()
                .map(|&binding| BindGroupEntry {
                    binding,
                    resource: inputs[binding as usize].as_entire_binding(),
                })
                .collect::<Vec<_>>();
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(name),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            Stage { pipeline, group }
        };
        let stages = [
            stage("choose", &[0, 1, 2]),
            stage("offsets", &[0, 2, 4]),
            stage("plant", &[0, 1, 2, 3, 4]),
        ];
        Self {
            source,
            marks,
            settings,
            counts,
            roots,
            stages,
            capacity,
        }
    }
    fn bytes(&self) -> usize {
        [
            &self.source,
            &self.marks,
            &self.settings,
            &self.counts,
            &self.roots,
        ]
        .iter()
        .map(|v| v.size() as usize)
        .sum()
    }
    fn run(&self, queue: &Queue, commands: &mut CommandEncoder, faces: &Faces, params: &[u8]) {
        queue.write_buffer(&self.settings, 0, params);
        if !faces.data.is_empty() {
            queue.write_buffer(&self.source, 0, faces.data.as_flattened());
        }
        let n = (faces.data.len() as u32).div_ceil(64);
        let mut pass = commands.begin_compute_pass(&ComputePassDescriptor {
            label: Some("Place vegetation"),
            timestamp_writes: None,
        });
        for (s, groups) in self.stages.iter().zip([n, 1, n]) {
            if groups > 0 {
                pass.set_pipeline(&s.pipeline);
                pass.set_bind_group(0, &s.group, &[]);
                pass.dispatch_workgroups(groups, 1, 1);
            }
        }
    }
}

pub struct Patch {
    sim: Scatter,
    geometry: Buffer,
    faces: Faces,
    centre: Option<[i32; 2]>,
    lean: bool,
    updates: u64,
    sent: u64,
    peak: usize,
    omitted: usize,
}
impl Patch {
    pub fn new(device: &Device, lean: bool) -> Result<Self> {
        let sim = Scatter::new(device, if lean { 4096 } else { 16384 }, false);
        let geometry = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("Shared tuft"),
            contents: &shape(lean),
            usage: BufferUsages::VERTEX,
        });
        ensure!(
            geometry.size() as usize + sim.bytes() <= BUDGET,
            "Cover exceeds vegetation reserve"
        );
        Ok(Self {
            sim,
            geometry,
            faces: Faces::default(),
            centre: None,
            lean,
            updates: 0,
            sent: 0,
            peak: 0,
            omitted: 0,
        })
    }
    pub fn roots(&self) -> &Buffer {
        &self.sim.roots
    }
    pub fn bytes(&self) -> usize {
        self.sim.bytes() + self.geometry.size() as usize
    }
    pub fn stats(&self) -> Value {
        json!({"work_blocks":self.faces.data.len(),"mesh_blocks":self.faces.rocks,"peak_blocks":self.peak,
            "omitted_blocks":self.omitted,"capacity":self.sim.capacity,"updates":self.updates,
            "uploaded_bytes":self.sent,"buffer_bytes":self.bytes()})
    }
    pub fn prepare(
        &mut self,
        queue: &Queue,
        commands: &mut CommandEncoder,
        frame: &Frame<'_>,
        changed: bool,
    ) {
        let centre = faces::centre(frame.focus);
        if self.centre == Some(centre) && !changed {
            return;
        }
        self.centre = Some(centre);
        let r = super::get();
        self.faces.gather(&frame.moving.pages, centre, r, self.lean);
        self.peak = self.peak.max(self.faces.data.len());
        self.omitted += self.faces.omitted;
        if self.faces.data.is_empty() {
            return;
        }
        let params = settings(
            r,
            &self.faces,
            self.lean,
            (self.geometry.size() / 80) as u32,
            self.sim.capacity,
        );
        self.sim.run(queue, commands, &self.faces, &params);
        self.updates += 1;
        self.sent += (params.len() + self.faces.data.len() * FACE) as u64;
    }
    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        if self.faces.data.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, self.geometry.slice(..));
        pass.draw_indirect(&self.sim.counts, 0);
    }
}

use super::*;
use crate::{
    capture,
    cover::Bed,
    gpu::pages::Page,
    lighting,
    math::{X, Z},
    mesh::TURF,
    wilds::land::{Chart, Trail},
};
use anyhow::anyhow;
use taktvale_action::frontier::{Mission, SAMPLE, units};

struct Output {
    bytes: Vec<u8>,
    total: u32,
    strata: [[usize; 2]; 2],
}
impl Output {
    fn stats(&self) -> Value {
        json!({"matched":self.total,"drawn":self.bytes.len()/SPROUT,"terrain":self.strata[0],"mesh":self.strata[1],
            "roots_sha256":capture::digest(&self.bytes)})
    }
}
fn probe(
    device: &Device,
    queue: &Queue,
    sim: &Scatter,
    faces: &Faces,
    recipe: &Recipe,
    lean: bool,
) -> Result<Output> {
    let staging = device.create_buffer(&BufferDescriptor {
        label: Some("Check emitted roots"),
        size: INDIRECT as u64 + sim.roots.size(),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut commands = device.create_command_encoder(&Default::default());
    let vertices = (shape(lean).len() / 80) as u32;
    let params = settings(recipe, faces, lean, vertices, sim.capacity);
    sim.run(queue, &mut commands, faces, &params);
    commands.copy_buffer_to_buffer(&sim.counts, 0, &staging, 0, INDIRECT as u64);
    commands.copy_buffer_to_buffer(&sim.roots, 0, &staging, INDIRECT as u64, sim.roots.size());
    queue.submit([commands.finish()]);
    let region = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    region.map_async(MapMode::Read, move |v| {
        let _ = tx.send(v);
    });
    device.poll(PollType::Wait)?;
    rx.recv()??;
    let data = region.get_mapped_range();
    let word = |i: usize| u32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
    let total = word(4);
    let drawn = word(1);
    ensure!(
        word(0) == vertices && drawn == total.min(sim.capacity) && word(2) == 0 && word(3) == 0,
        "Invalid draw counts"
    );
    let bytes = data[INDIRECT..INDIRECT + drawn as usize * SPROUT].to_vec();
    let mut strata = [[0; 2]; 2];
    for row in bytes.as_chunks::<SPROUT>().0 {
        let f = |i: usize| f32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
        let moss = f(3) < 0.;
        let layer = if moss { &recipe.moss } else { &recipe.grass };
        let mesh = row[19] != 0;
        ensure!(
            (0..4).chain(6..8).all(|i| f(i).is_finite()) && f(1) >= 0.025,
            "Invalid sprout position"
        );
        let [min, max] = layer.height_m;
        ensure!(
            f(3).abs() + 1e-5 >= min && f(3).abs() <= max + 1e-5,
            "Height outside recipe"
        );
        ensure!(
            f32::from(row[17] as i8) / 127. + 0.004 >= layer.min_up,
            "Slope outside recipe"
        );
        ensure!(
            (f(6) * f(6) + f(7) * f(7) - 1.).abs() < 0.001,
            "Invalid rotation"
        );
        strata[usize::from(mesh)][usize::from(moss)] += 1;
    }
    Ok(Output {
        bytes,
        total,
        strata,
    })
}
pub async fn check(recipe: &Recipe) -> Result<()> {
    let adapter = Instance::new(&InstanceDescriptor::from_env_or_default())
        .request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    let (device, queue) = adapter.request_device(&DeviceDescriptor::default()).await?;
    let lean = lighting::get().lean;
    let sim = Scatter::new(&device, if lean { 4096 } else { 16384 }, true);
    let mut control = Recipe::load("default")?;
    for layer in [&mut control.grass, &mut control.moss] {
        layer.terrain_per_m2 = 32.;
        layer.mesh_per_m2 = 32.;
        layer.threshold = 0.;
        layer.wet_bias = 1.;
        layer.min_up = 0.6;
    }
    let mut test = Mesh::default();
    let mut bed = Bed::new([-64, 128], [0, 0]);
    bed.soil[0] = [255, 255];
    bed.soil[1][1] = 255;
    test.bed = Some(bed);
    test.tri([Y, Y + X, Y + Z], Y, 0, TURF);
    test.tri([Y, Y + Z, Y + X], -Y, 0, TURF);
    test.tri([Y + Z, Y + Z * 2., Y + Z + X], Y, 0, TURF);
    test.tri([Y + X, Y + X * 2., Y + X + Z + Y], Y, 0, 14.);
    test.tri([Y, Y + X, Y * 2.], Z, 0, 14.);
    let mut f = Faces::default();
    f.gather(&[Page::new(test)?], [0, 0], &control, false);
    let run = |s: &Scatter, faces: &Faces, r: &Recipe, lean: bool| {
        probe(&device, &queue, s, faces, r, lean)
    };
    let fixed = run(&sim, &f, &control, false)?;
    ensure!(
        fixed.strata[0] == [16; 2] && fixed.strata[1].iter().all(|&v| (22..=23).contains(&v)),
        "Unexpected ground or mesh density"
    );
    for row in fixed.bytes.as_chunks::<SPROUT>().0 {
        let [x, y, z] = [0, 4, 8].map(|i| f32::from_le_bytes(row[i..i + 4].try_into().unwrap()));
        let (base, height) = if row[19] == 0 { (0., 1.) } else { (1., 1. + z) };
        ensure!(
            x >= base && z >= 0. && x + z <= base + 1.00001 && (y - height).abs() < 1e-5,
            "A root left its triangle"
        );
    }
    let mut masked = control.clone();
    masked.moss.threshold = 1.;
    masked.moss.wet_bias = -1.;
    let meadow = run(&sim, &f, &masked, false)?;
    ensure!(
        meadow.strata[0] == [16, 0] && meadow.strata[1] == [fixed.strata[1][0], 0],
        "Moisture or threshold mask leaked across layers"
    );
    let small = Scatter::new(&device, 17, true);
    let capped = run(&small, &f, &control, false)?;
    ensure!(
        capped.total == fixed.total
            && capped.bytes.len() == 17 * SPROUT
            && capped.bytes == run(&small, &f, &control, false)?.bytes,
        "Unstable budget selection"
    );
    ensure!(
        run(&sim, &Faces::default(), &control, false)?.total == 0,
        "Stale indirect count"
    );
    control.seed ^= 1;
    ensure!(
        run(&sim, &f, &control, false)?.bytes != fixed.bytes,
        "Seed had no effect"
    );
    let m = Mission::read(SAMPLE.as_bytes()).map_err(|e| anyhow!(e))?;
    let chart = Chart::expedition(units(m.spawn[0]), &m.land);
    let mut trail = Trail::new(chart, lean);
    let mut first = None;
    let mut retained = None;
    let mut locations = vec![];
    for cell in [[21, 15], [33, 9], [54, 16], [6, 21], [21, 15]] {
        let at = chart.cell(cell);
        let mut moving = Mesh::default();
        trail.place(at, &mut moving)?;
        f.gather(&moving.pages, faces::centre(at), recipe, lean);
        let row = run(&sim, &f, recipe, lean)?;
        locations.push(json!({"cell":cell,"blocks":f.data.len(),"omitted_blocks":f.omitted,"roots":row.stats()}));
        if cell == [21, 15] && first.is_none() && row.total <= sim.capacity && f.omitted == 0 {
            let [x, z] = faces::centre(at);
            f.gather(&moving.pages, [x + 4, z], recipe, lean);
            let nearby = run(&sim, &f, recipe, lean)?;
            if nearby.total <= sim.capacity && f.omitted == 0 {
                let common = |out: &Output| {
                    let mut roots = out
                        .bytes
                        .as_chunks::<SPROUT>()
                        .0
                        .iter()
                        .copied()
                        .filter(|b| {
                            let coord = |idx: usize| {
                                f32::from_le_bytes(b[idx..idx + 4].try_into().unwrap())
                            };
                            (coord(0) - x as f32).abs() < 4. && (coord(8) - z as f32).abs() < 4.
                        })
                        .collect::<Vec<_>>();
                    roots.sort_unstable();
                    roots
                };
                let a = common(&row);
                ensure!(
                    a == common(&nearby),
                    "A shift moved roots within the common area"
                );
                retained = Some(a.len());
            }
        }
        if cell == [21, 15] {
            if let Some(ref a) = first {
                ensure!(a == &row.bytes, "Changed cover after revisiting a tile");
            }
            first = Some(row.bytes);
        }
    }
    println!(
        "{}",
        json!({"adapter":adapter.get_info().name,"profile":recipe.summary(),"lean":lean,"capacity":sim.capacity,
        "common_roots":retained,"bounds":true,"repeat":true,"limit":true,"seed":true,"probes":locations})
    );
    Ok(())
}

use super::*;
use crate::{
    gpu::{Frame, Gpu, H, Mode, W, pages::Page},
    lighting,
    math::{Lens, X, Z},
    mesh::{Mesh, TURF, WATER},
    wilds::land,
};
use std::{fs, io::Write};

fn island() -> Mesh {
    let mut m = land::horizon();
    m.pond = Some(-0.38);
    let a = V(-186., -0.38, -186.);
    m.quad(
        [a, a + Z * 372., a + (Z + X) * 372., a + X * 372.],
        Y,
        0x278485,
        WATER,
    );
    let mut rng = Noise::seed(2643);
    for i in 0..44 {
        let phi = i as f32 * 2.39996;
        let p = Z.offset(phi) * rng.between(23., 99.);
        let r = rng.between(0.36, 5.3);
        m.stone(
            p - Y * (r * 0.58 + 0.24),
            V(r * 1.7, r, r * 1.38),
            9,
            0x797e76,
            14.,
        );
    }
    m
}
fn bank() -> Result<std::sync::Arc<Page>> {
    use std::f32::consts::TAU;
    let mut m = Mesh::default();
    let mut rng = Noise::seed(9417);
    let point = |phi: f32, u: f32| {
        let r = 4.7 + (phi * 3.).sin() * 0.32 + (phi * 5.).cos() * 0.29;
        Z.offset(phi) * (r * u) - Y * (0.02 + 0.08 * u * u + 0.87 * u.powi(9))
    };
    for i in 0..64 {
        let a = i as f32 / 64. * TAU;
        let b = (i + 1) as f32 / 64. * TAU;
        m.tri(
            [point(a, 0.), point(a, 0.61), point(b, 0.61)],
            Y,
            0x96ab50,
            TURF,
        );
        for (u, v) in [(0.61, 0.83), (0.83, 0.91), (0.91, 1.)] {
            m.quad(
                [point(a, u), point(b, u), point(b, v), point(a, v)],
                Y,
                0x829e53,
                TURF,
            );
        }
        let r = rng.between(0.12, 0.64);
        m.stone(
            point(a, rng.between(0.82, 0.90)) - Y * r * 0.18,
            V(r, r * 0.69, r * 0.88),
            6,
            0x87806c,
            14.,
        );
    }
    for i in 0..560 {
        let p = point(i as f32 * 2.39996, rng.between(0.04, 0.82));
        let h = rng.between(0.106, 0.28);
        let (form, tint, factor) = match i % 35 {
            0..=2 => (Form::Star, 0xffe182, 1.25),
            4..=6 => (Form::Lupine, 0xbe8cff, 1.52),
            8..=10 => (Form::Fern, 0x79a945, 1.4),
            _ => (
                Form::Tussock,
                rng.choice(&[0x829f43, 0xc6bb50, 0x96a438]),
                1.,
            ),
        };
        Plant::new(form, p - Y * 0.024, h * factor, h, rng.next() * TAU, tint).plant(&mut m);
    }
    Page::new(m)
}
fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    File::create_new(dir.join(name))?.write_all(bytes)?;
    Ok(())
}

pub(super) fn study(dir: &Path, orbit: Option<(Form, usize, u32)>) -> Result<()> {
    ensure!(!dir.try_exists()?, "Use a new tree study directory");
    if let Some((_, variant, count)) = orbit {
        ensure!(
            variant < 2 && (2..=360).contains(&count),
            "Choose variant 0 or 1 and 2 to 360 frames"
        );
    }
    let profile = get();
    let gpu = pollster::block_on(Gpu::new(None, &island()))?;
    let shore = bank()?;
    fs::create_dir(dir)?;
    let mut shots = vec![];
    let mut notes =
        String::from("# Tree study\n\n[Growth settings](trees.json) · [All frames](study.json)\n");
    for (name, form) in [("fir", Form::Fir), ("maple", Form::Maple)] {
        let rule = profile.species(form);
        for variant in 0..2 {
            if orbit.is_some_and(|(f, v, _)| f != form || v != variant) {
                continue;
            }
            let yaw = if variant == 0 { 0.36 } else { -0.36 };
            let h = 8.7 * rule.scale();
            let root = Plant::new(form, V::default(), h, h * 0.92, yaw, rule.palette(variant));
            let mut tree = Mesh::default();
            root.plant(&mut tree);
            let mut moving = Mesh::default();
            moving.pages.push(shore.clone());
            moving.pages.push(Page::new(tree)?);
            let skeleton = skeleton::Crown::new(rule, form, variant);
            let diagram = format!("{name}-{variant}.json");
            save(
                dir,
                &diagram,
                &serde_json::to_vec_pretty(&skeleton.inspect(name, variant))?,
            )?;
            notes.push_str(&format!(
                "\n## {name} {variant}\n\n[Branch positions]({diagram})\n"
            ));
            let n = orbit.map_or(3, |(_, _, count)| count);
            for i in 0..n {
                let (radius, angle, file, tick) = if orbit.is_some() {
                    (
                        1.17,
                        (i as f32 / (n - 1) as f32 - 0.5) * 2.31,
                        format!("frame-{i:04}.png"),
                        i * 2,
                    )
                } else {
                    let label = ["near", "middle", "far"][i as usize];
                    (
                        [1.17, 3.92, 9.42][i as usize],
                        0.,
                        format!("{name}-{variant}-{label}.png"),
                        87,
                    )
                };
                let centre = Y * (0.505 * h);
                let eye = centre + V(0., 0.071, 1.).offset(angle + 0.32) * (h * radius);
                let forward = (centre - eye).unit();
                let right = forward.cross(Y).unit();
                let lens = Lens {
                    eye,
                    forward,
                    right,
                    up: right.cross(forward),
                    aspect: W as f32 / H as f32,
                    focal: 1.90,
                };
                let level =
                    root.model(eye, lens.focal, lighting::get().lean) % super::super::LEVELS;
                let image = gpu.pixels(&Frame {
                    lens,
                    mode: Mode::Colour,
                    seconds: tick as f32 / 60.,
                    focus: V::default(),
                    moving: &moving,
                    overlay: &[],
                })?;
                capture::png(&dir.join(&file), &image)?;
                if n <= 3 || i == 0 || i == n / 2 || i == n - 1 {
                    notes.push_str(&format!(
                        "\n![{name} {variant}, detail {level}, tick {tick}]({file})\n"
                    ));
                }
                shots.push(json!({"file":file,"species":name,"variant":variant,"height_m":h,"tick":tick,
                    "detail":level,"lens":lens.record(),"pixels":capture::digest(&image),"view_triangles":gpu.page_stats()["vegetation"]["view_triangles"]}));
            }
        }
    }
    let data = json!({"version":1,"presentation":lighting::get().record(),"size":[W,H],"adapter":gpu.info.name,
        "frames_per_second":30,"images":shots,"library":profile.check_budget()?.stats()});
    save(dir, "study.json", &serde_json::to_vec_pretty(&data)?)?;
    save(dir, "trees.json", profile.text().as_bytes())?;
    save(dir, "REPORT.md", notes.as_bytes())?;
    println!(
        "{}",
        json!({"frames":shots.len(),"adapter":gpu.info.name,"library":data["library"]})
    );
    Ok(())
}

fn mask(gpu: &Gpu, lens: Lens, plant: &Mesh) -> Result<Vec<bool>> {
    let take = |moving| {
        gpu.pixels(&Frame {
            lens,
            mode: Mode::Depth,
            seconds: 1.25,
            focus: V::default(),
            moving,
            overlay: &[],
        })
    };
    let empty = Mesh::default();
    let reference = take(&empty)?;
    let result = take(plant)?;
    Ok(result
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.as_chunks::<4>().0)
        .map(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 4))
        .collect())
}

pub(super) fn transitions() -> Result<()> {
    let mut stage = land::horizon();
    stage.pond = None;
    let gpu = pollster::block_on(Gpu::new(None, &stage))?;
    let lean = lighting::get().lean;
    let mut rows = vec![];
    for (name, form) in [("fir", Form::Fir), ("maple", Form::Maple)] {
        let s = get().species(form);
        for (variant, yaw) in [0.36, -0.36].into_iter().enumerate() {
            let h = 5.3 * s.scale();
            let tree = Plant::new(form, V::default(), h, h * 0.92, yaw, s.palette(variant));
            let mut m = Mesh::default();
            tree.plant(&mut m);
            let mut placed = Mesh::default();
            placed.pages.push(Page::new(m)?);
            for (view, d) in [0., 2.1, 4.2].into_iter().enumerate() {
                let back = V(0., 0.074, 1.).offset(d).unit();
                let forward = -back;
                let right = forward.cross(Y).unit();
                let lens = |distance| Lens {
                    eye: Y * (0.52 * h) + back * distance,
                    forward,
                    right,
                    up: right.cross(forward),
                    aspect: W as f32 / H as f32,
                    focal: 1.90,
                };
                let level = |v: Lens| tree.model(v.eye, v.focal, lean) % super::super::LEVELS;
                for target in [2, 1] {
                    let (mut near, mut far) = (0.15 * h, 30. * h);
                    for _ in 0..23 {
                        let mid = (near + far) * 0.5;
                        if level(lens(mid)) >= target {
                            near = mid
                        } else {
                            far = mid
                        }
                    }
                    let a = lens(near * 0.99999);
                    let b = lens(far * 1.00001);
                    ensure!(
                        level(a) == target && level(b) == target - 1,
                        "Failed to bracket detail change"
                    );
                    let high = mask(&gpu, a, &placed)?;
                    let low = mask(&gpu, b, &placed)?;
                    let count = |list: &[bool]| list.iter().filter(|&&v| v).count();
                    let common = high.iter().zip(&low).filter(|(x, y)| **x && **y).count();
                    let (n, f) = (count(&high), count(&low));
                    ensure!(n > 0 && f > 0, "Tree invisible near detail change");
                    rows.push(json!({"species":name,"variant":variant,"view":view,"from":target,"metres":near,
                        "near_pixels":n,"far_pixels":f,"common":common,
                        "ratio":f as f32/n as f32,"iou":common as f32/(n+f-common)as f32}));
                }
            }
        }
    }
    println!(
        "{}",
        json!({"adapter":gpu.info.name,"presentation":lighting::get().record(),"measurements":rows})
    );
    Ok(())
}

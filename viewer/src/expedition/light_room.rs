use crate::{
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting::{self, Bounce},
    math::*,
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

const DIFFUSE: f32 = 19.;

fn room() -> Mesh {
    let mut m = Mesh::default();
    m.sky();
    m.block(V(0., -0.1, 0.), V(6.4, 0.2, 8.), 0xe9e9e9, DIFFUSE);
    for (side, colour) in [(-1., 0xf83211), (1., 0x144df8)] {
        m.block(V(3.22 * side, 2., 0.), V(0.3, 4., 8.), colour, DIFFUSE);
    }
    m.block(V(0., 2., -4.), V(6.4, 4., 0.15), 0xb5b5b5, DIFFUSE);
    m
}

fn centre(pixels: &[u8]) -> [f64; 3] {
    const EXTENT: u32 = 17;
    let mut sum = [0_u32; 3];
    for y in H / 2 - EXTENT..H / 2 + EXTENT {
        for x in W / 2 - EXTENT..W / 2 + EXTENT {
            let i = ((y * W + x) * 4) as usize;
            for c in 0..3 {
                sum[c] += u32::from(pixels[i + c]);
            }
        }
    }
    sum.map(|v| f64::from(v) / f64::from(4 * EXTENT * EXTENT))
}

pub fn run(path: &Path) -> Result<()> {
    ensure!(
        lighting::get().bounce() != Bounce::Off,
        "Enable the lighting lab with --gi on"
    );
    let m = room();
    let mut gpu = pollster::block_on(Gpu::new(None, &m))?;
    gpu.controlled = true;
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "bounces":gpu.passes,"field_bytes":gpu.field_bytes(),"levels":gpu.levels,"size":[W,H],"centre_patch":[34,34],"checks":{}});
    let eye = V(0., 4.61, 7.83);
    let forward = -eye.unit();
    let mut shot = |name: &str,
                    side: f32,
                    screen: bool,
                    pass: Bounce,
                    focal: f32,
                    radius: f32|
     -> Result<([f64; 3], String)> {
        let mut moving = Mesh::default();
        let lamp = V(side * 1.96, 1.89, 0.);
        moving.light(lamp, radius, 0xffffff, 12.);
        moving.stone(
            lamp,
            V(0.095, 0.095, 0.095),
            10,
            0xffffff,
            crate::mesh::GLOW,
        );
        if screen {
            moving.block(V(-0.94, 2., 0.), V(0.22, 4., 8.), 0, DIFFUSE);
        }
        let lens = Lens {
            eye,
            forward,
            right: X,
            up: X.cross(forward),
            aspect: W as f32 / H as f32,
            focal,
        };
        gpu.bounce = pass;
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: V::default(),
            seconds: 0.,
            mode: Mode::Colour,
            moving: &moving,
            overlay: &[],
        })?;
        let value = centre(&pixels);
        let digest = format!("{:x}", Sha256::digest(&pixels));
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"rgb":value,"sha256":digest,"lamp":lamp.array(),"blocker":screen,"focal":focal,"radius":radius});
        Ok((value, digest))
    };
    let (direct, _) = shot("direct", -1., false, Bounce::Off, 1.85, 1.9)?;
    let (red, before) = shot("left", -1., false, Bounce::Only, 1.85, 1.9)?;
    let (blocked, _) = shot("blocked", -1., true, Bounce::Only, 1.85, 1.9)?;
    let (blue, _) = shot("right", 1., false, Bounce::Only, 1.85, 1.9)?;
    let (reveal, after) = shot("reveal", -1., false, Bounce::Only, 1.85, 1.9)?;
    let (narrow, _) = shot("offscreen", -1., false, Bounce::Only, 9.75, 1.9)?;
    let (both, _) = shot("combined", -1., false, Bounce::On, 1.85, 1.9)?;
    let (near, _) = shot("near", -1., false, Bounce::On, 1.85, 4.2)?;
    let (covered, _) = shot("screened", -1., true, Bounce::On, 1.85, 4.2)?;
    let checks = [
        ("local_shadow", near[1] > 35. && covered[1] < near[1] * 0.31),
        ("no_direct", direct.iter().all(|&channel| channel < 1.)),
        ("red_bounce", red[0] > 18. && red[0] > red[2] * 2.),
        ("blue_bounce", blue[2] > 18. && blue[2] > blue[0] * 2.),
        ("occluded", blocked[0] < red[0] * 0.17),
        ("restored", red == reveal && before == after),
        (
            "outside_view",
            narrow[0] > 18. && narrow[0] > narrow[2] * 2.,
        ),
        ("composite", both[0] > 5. && both[0] > both[2] * 2.),
    ];
    for (name, ok) in checks {
        report["checks"][name] = json!(ok);
    }
    let accepted = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(accepted);
    writeln!(
        fs::File::create_new(path.join("lighting.json"))?,
        "{report}"
    )?;
    println!("{report}");
    ensure!(accepted, "Diffuse bounce checks failed");
    Ok(())
}

pub fn relay(path: &Path) -> Result<()> {
    ensure!(
        lighting::get().bounce() != Bounce::Off,
        "Enable indirect lighting with --gi on"
    );
    let mut room = Mesh::default();
    room.sky();
    room.block(V(2.1, -0.24, 0.), V(6.2, 0.48, 9.), 0xffffff, DIFFUSE);
    room.block(V(-1.25, 0.985, 0.), V(0.36, 1.97, 9.), 0, DIFFUSE);
    room.block(V(-3.71, 1.65, 0.), V(0.96, 3.30, 9.), 0xff180b, DIFFUSE);
    let eye = V(0., 2.92, 5.66);
    let forward = -eye.unit();
    let lens = Lens {
        eye,
        forward,
        right: X,
        up: X.cross(forward),
        aspect: W as f32 / H as f32,
        focal: 2.05,
    };
    let mut gpu = pollster::block_on(Gpu::new(None, &room))?;
    gpu.controlled = true;
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "field_bytes":gpu.field_bytes(),"levels":gpu.levels,"size":[W,H],"centre_patch":[34,34]});
    let mut shot = |name: &str,
                    passes: u8,
                    reflector: bool,
                    light: bool|
     -> Result<([f64; 3], String)> {
        let mut moving = Mesh::default();
        if light {
            moving.light(V(-2.28, 1.46, 0.), 1.74, 0xffffff, 22.);
        }
        moving.block(
            V(0., 5.12, 0.),
            V(8.8, 1.12, 9.),
            if reflector { 0xffffff } else { 0 },
            DIFFUSE,
        );
        gpu.passes = passes.max(1);
        gpu.bounce = if passes == 0 {
            Bounce::Off
        } else {
            Bounce::Only
        };
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: V::default(),
            seconds: 0.,
            mode: Mode::Colour,
            moving: &moving,
            overlay: &[],
        })?;
        let value = centre(&pixels);
        let digest = format!("{:x}", Sha256::digest(&pixels));
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"rgb":value,"sha256":digest,"passes":passes,"white_ceiling":reflector,"light":light});
        Ok((value, digest))
    };
    let (direct, _) = shot("direct", 0, true, true)?;
    let (single, _) = shot("single", 1, true, true)?;
    let (double, before) = shot("double", 2, true, true)?;
    let (black, _) = shot("black", 2, false, true)?;
    let (dark, _) = shot("dark", 2, true, false)?;
    let (_, after) = shot("restore", 2, true, true)?;
    let checks = [
        ("no_direct", direct.iter().all(|&v| v < 1.)),
        ("single_blocked", single.iter().all(|&v| v < 1.)),
        (
            "indirect_red",
            double[0] > 5. && double[0] > 2.5 * double[2],
        ),
        ("black_ceiling", black.iter().all(|&v| v < 1.)),
        ("no_memory", dark.iter().all(|&v| v < 1.)),
        ("restore", before == after),
    ];
    for (name, ok) in checks {
        report["checks"][name] = json!(ok);
    }
    let ok = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(ok);
    writeln!(fs::File::create_new(path.join("relay.json"))?, "{report}")?;
    println!("{report}");
    ensure!(ok, "Second diffuse bounce checks failed");
    Ok(())
}

pub fn grids(path: &Path) -> Result<()> {
    ensure!(
        lighting::get().levels() == 3,
        "Use --gi-levels 3 to compare all grids"
    );
    let mut room = Mesh::default();
    room.sky();
    room.block(V(0., -0.11, 0.), V(5., 0.22, 5.), 0xffffff, DIFFUSE);
    room.block(V(-1.37, 0.65, 0.), V(0.10, 1.30, 1.82), 0xff0e0b, DIFFUSE);
    let far = X * 27.5;
    room.block(far - Y * 0.3, V(16., 0.6, 13.), 0xffffff, DIFFUSE);
    room.block(
        far + V(-4.61, 3.2, 0.),
        V(0.78, 6.4, 12.),
        0x1847ff,
        DIFFUSE,
    );

    let mut gpu = pollster::block_on(Gpu::new(None, &room))?;
    gpu.controlled = true;
    gpu.bounce = Bounce::Only;
    gpu.passes = 1;
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "field_bytes":gpu.field_bytes(),"bounces":gpu.passes,"shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "size":[W,H],"centre_patch":[34,34],"checks":{}});
    let mut reference = Vec::new();
    let mut shot = |name: &str,
                    levels: u8,
                    distant: bool,
                    focus_x: f32,
                    wall: bool,
                    lit: bool|
     -> Result<([f64; 3], String)> {
        let mut moving = Mesh::default();
        let (point, offset, lamp, radius, energy) = if distant {
            if wall {
                moving.block(far + V(-1.72, 3.0, 0.), V(0.6, 6., 12.), 0, DIFFUSE);
            }
            (far, V(0., 7.1, 11.), far + V(-2.66, 2.55, 0.), 2.55, 31.)
        } else {
            if wall {
                moving.block(V(-0.59, 0.86, 0.), V(0.13, 1.72, 4.), 0, DIFFUSE);
            }
            (
                V::default(),
                V(0., 1.63, 2.56),
                V(-1.045, 0.63, 0.),
                0.435,
                18.,
            )
        };
        if lit {
            moving.light(lamp, radius, 0xffffff, energy);
        }
        let forward = -offset.unit();
        let lens = Lens {
            eye: point + offset,
            forward,
            right: X,
            up: X.cross(forward),
            aspect: W as f32 / H as f32,
            focal: 7.7,
        };
        gpu.levels = levels;
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: X * focus_x,
            seconds: 0.,
            mode: Mode::Colour,
            moving: &moving,
            overlay: &[],
        })?;
        if name == "distant" {
            reference = pixels.clone();
        }
        if name == "shift" {
            let mut max = 0;
            let mut changed = 0;
            for (a, b) in reference
                .as_chunks::<4>()
                .0
                .iter()
                .zip(pixels.as_chunks::<4>().0)
            {
                if a != b {
                    changed += 1;
                    for k in 0..3 {
                        max = max.max(a[k].abs_diff(b[k]));
                    }
                }
            }
            report["shift_error"] = json!({"pixels":changed,"maximum":max});
        }
        let value = centre(&pixels);
        let hash = format!("{:x}", Sha256::digest(&pixels));
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"rgb":value,"sha256":hash,"levels":levels,"focus_x":focus_x,"lit":lit,"blocked":wall,
            "point":point.array(),"lamp":lamp.array(),"radius":radius});
        Ok((value, hash))
    };
    let (base, _) = shot("base", 1, false, 0., false, true)?;
    let (small, initial) = shot("detail", 2, false, 0., false, true)?;
    let (closed, _) = shot("shade", 3, false, 0., true, true)?;
    let (missing, _) = shot("short", 2, true, 0., false, true)?;
    let (blue, reach) = shot("distant", 3, true, 0., false, true)?;
    let (covered, _) = shot("covered", 3, true, 0., true, true)?;
    let (dark, _) = shot("off", 3, true, 0., false, false)?;
    let (_, shift) = shot("shift", 3, true, -1.25, false, true)?;
    let (_, restore) = shot("restore", 3, true, 0., false, true)?;
    let (_, again) = shot("return", 2, false, 0., false, true)?;

    let mut transition = Vec::new();
    for k in 0..=16 {
        let (v, _) = shot(
            &format!("edge-{k:02}"),
            2,
            false,
            -4. - k as f32 * 0.25,
            false,
            true,
        )?;
        transition.push(v[0]);
    }
    let jump = transition
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0., f64::max);
    report["max_red_step"] = json!(jump);
    let checks = [
        (
            "fine_receiver",
            small[0] > 12. && small[0] > base[0] + 8. && small[0] > 2.5 * small[2],
        ),
        ("fine_shadow", closed[0] < small[0] * 0.2),
        (
            "extended_receiver",
            missing.iter().all(|&c| c < 1.) && blue[2] > 12. && blue[2] > blue[0] * 2.5,
        ),
        ("distant_shadow", covered[2] < blue[2] * 0.2),
        ("lamp_removed", dark.iter().all(|&c| c < 1.)),
        ("world_grid", reach == shift),
        ("restored", reach == restore && initial == again),
        (
            "handover",
            jump < 0.38 * small[0]
                && transition[0] > small[0] * 0.9
                && transition[16] < small[0] * 0.2,
        ),
    ];
    for (name, ok) in checks {
        report["checks"][name] = json!(ok);
    }
    let ok = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(ok);
    writeln!(fs::File::create_new(path.join("grids.json"))?, "{report}")?;
    println!("{report}");
    ensure!(ok, "Grid lighting checks failed");
    Ok(())
}

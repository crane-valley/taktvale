use crate::{
    actors::{Walker, traveller},
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting,
    math::*,
    mesh::*,
};
use anyhow::{Result, bail};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

fn set(scale: f32) -> Mesh {
    let mut m = Mesh::default();
    m.sky();
    let arc = |j: i32, s: f32| {
        let theta = std::f32::consts::FRAC_PI_2 * (j as f32 / 24.).clamp(0., 1.);
        let y = if j > 24 { 14. } else { 2. - 2. * theta.cos() };
        let z = if j < 0 { -12. } else { 1.8 + 2. * theta.sin() };
        (
            V(s * 18., y - 0.04, z) * scale,
            V(0., theta.cos(), -theta.sin()),
        )
    };
    for i in -1..25 {
        for (j, s) in [
            (i, -1.),
            (i, 1.),
            (i + 1, 1.),
            (i, -1.),
            (i + 1, 1.),
            (i + 1, -1.),
        ] {
            let (p, n) = arc(j, s);
            m.vertex(p, n, V::rgb(0x253751), 24.);
        }
    }
    m.taper(
        -Y * 0.041,
        V::default(),
        [2.17 * scale, 2.17 * scale],
        96,
        0x405166,
        8.,
    );
    m.halo(Y * 0.001, X, Z, 2.09 * scale, 0xe2ad69, GOLD);
    m.light(V(1.69, 2.4, -1.98) * scale, 5.8 * scale, 0xffddb4, 3.4);
    m.light(V(-1.91, 1.45, 1.03) * scale, 4.26 * scale, 0x82d5ff, 3.1);
    m.light(V(0., 1.75, 2.79) * scale, 3.32 * scale, 0x5dc6b5, 3.9);
    m
}

fn camera(eye: V, target: V, focal: f32) -> Lens {
    let forward = (target - eye).unit();
    let right = forward.cross(Y).unit();
    Lens {
        eye,
        forward,
        right,
        up: right.cross(forward),
        aspect: W as f32 / H as f32,
        focal,
    }
}

fn warden(id: usize, m: &mut Mesh) -> Lens {
    let base = Walker {
        feet: V::default(),
        yaw: 0.32,
        stride: 0.,
        time: 0.19,
        lower: 0.,
        air: false,
        cloak: 0xe94526,
        swing: 0.,
        blade_tip: None,
    };
    match id {
        0 => {
            for (x, yaw, colour) in [
                (-1.32, -2.66, 0x1fa791),
                (0., 0.33, 0xe94526),
                (1.33, 1.55, 0x8853cb),
            ] {
                let blade_tip = if x > 1. {
                    Some(V(0.987, 0.12, -0.55))
                } else {
                    None
                };
                traveller(
                    m,
                    &Walker {
                        feet: X * x,
                        yaw,
                        cloak: colour,
                        blade_tip,
                        ..base
                    },
                );
            }
            camera(V(0., 1.24, -6.1), Y * 1.028, 5.03)
        }
        1 => {
            traveller(m, &base);
            camera(V(-0.46, 1.405, -2.2), Y * 1.395, 3.52)
        }
        2 => {
            traveller(
                m,
                &Walker {
                    yaw: 2.73,
                    stride: 1.42,
                    ..base
                },
            );
            camera(V(0.37, 1.31, -3.7), Y * 1.025, 3.01)
        }
        _ => {
            traveller(
                m,
                &Walker {
                    yaw: -0.84,
                    stride: 0.75,
                    cloak: 0xe84329,
                    swing: 0.93,
                    blade_tip: Some(V(2.06, 1.35, -0.58)),
                    ..base
                },
            );
            camera(V(0.1, 1.09, -4.45), V(0.47, 1.04, 0.), 3.55)
        }
    }
}

fn bellback(id: usize, m: &mut Mesh) -> Lens {
    crate::battle::beast::study(id, m);
    let (eye, focus, focal) = [
        (V(-0.4, 3.7, -11.2), Y * 2.54, 2.793),
        (V(0.8, 2.71, -6.86), V(0.22, 2.668, -1.95), 3.04),
        (V(-1.42, 4.55, -11.3), Y * 2.67, 2.7),
        (V(1.28, 1.68, -10.4), Y * 2.635, 2.70),
    ][id];
    camera(eye, focus, focal)
}

type Pose = fn(usize, &mut Mesh) -> Lens;

pub fn run(name: &str, path: &Path) -> Result<()> {
    let (scale, pose): (f32, Pose) = match name {
        "warden" => (1., warden),
        "bellback" => (2.24, bellback),
        _ => bail!("Expected study warden|bellback NEW_DIRECTORY"),
    };
    let studio = set(scale);
    let gpu = pollster::block_on(Gpu::new(None, &studio))?;
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"model":name,"size":[W,H],"adapter":gpu.info.name,"characters":crate::rig::identity(),
        "presentation":lighting::get().record(),"shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes()))});
    for (id, label) in ["lineup", "detail", "stride", "action"]
        .into_iter()
        .enumerate()
    {
        let mut moving = Mesh::default();
        let lens = pose(id, &mut moving);
        let frame = Frame {
            lens,
            mode: Mode::Colour,
            moving: &moving,
            seconds: 0.19,
            focus: Y * scale,
            overlay: &[],
        };
        let bytes = gpu.pixels(&frame)?;
        let file = format!("{label}.png");
        capture::png(&path.join(&file), &bytes)?;
        report["images"][file] = json!({"sha256":format!("{:x}",Sha256::digest(&bytes)),
            "camera":lens.record(),"triangles":gpu.studio.count(&moving)/3});
    }
    report["buffers"] = gpu.studio.memory();
    writeln!(fs::File::create_new(path.join("study.json"))?, "{report}")?;
    println!("{report}");
    Ok(())
}

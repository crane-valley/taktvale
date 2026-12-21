use crate::{
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting::{self, Bounce, Post},
    math::*,
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

fn patch(pixels: &[u8], offset: i32) -> f64 {
    let mut sum = 0;
    for y in H / 2 - 18..H / 2 + 18 {
        let i = ((y * W + W / 2) as i32 + offset) as usize * 4;
        sum += u32::from(pixels[i]);
    }
    f64::from(sum) / 36.
}

pub fn run(path: &Path) -> Result<()> {
    let look = lighting::get();
    ensure!(
        look.light == 0 && !look.lean && look.finish() != Post::Off,
        "Use full daylight and --post on for sun-lab"
    );
    let mut room = Mesh::default();
    room.sky();
    room.block(V(0., -0.24, 0.), V(40., 0.48, 40.), 0x928577, 19.);
    room.block(V(0., 2., -10.), V(38., 6., 0.3), 0x283048, 19.);
    let mut gpu = pollster::block_on(Gpu::new(None, &room))?;
    gpu.bounce = Bounce::Off;
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "size":[W,H],"sample_rows":36});
    let sun = look.sun();
    let mut shot = |name: &str, height: Option<f32>, canopy: bool| -> Result<(f64, u32, String)> {
        let mut moving = Mesh::default();
        let mut lens = Lens {
            eye: V(0., 1.7, 8.),
            forward: -Z,
            right: X,
            up: Y,
            aspect: W as f32 / H as f32,
            focal: 1.65,
        };
        if let Some(h) = height {
            gpu.post = Post::Off;
            lens.eye = Y * 4.2;
            lens.forward = -Y;
            lens.up = -Z;
            // The east edge projects to the middle of the same receiver at both heights.
            moving.block(V(sun.0 * h / sun.1 - 2., h, 0.), V(4., 0.05, 18.), 0, 19.);
        } else {
            gpu.post = Post::Shafts;
            if canopy {
                moving.block(V(0., 4.4, -1.), V(24., 0.23, 31.), 0, 19.);
            }
        }
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: V::default(),
            seconds: 0.,
            mode: Mode::Colour,
            moving: &moving,
            overlay: &[],
        })?;
        let digest = format!("{:x}", Sha256::digest(&pixels));
        let profile: Vec<f64> = (-50..=50).map(|x| patch(&pixels, x)).collect();
        let mid = profile[50];
        let shade = profile[0];
        let range = profile[100] - shade;
        let width = profile
            .iter()
            .filter(|&&v| v > shade + range * 0.2 && v < shade + range * 0.8)
            .count() as u32;
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"centre":mid,"sha256":digest,"height":height,"covered":canopy,
            "columns":profile,"width":width,"range":range});
        Ok((mid, width, digest))
    };
    let (clear, _, first) = shot("open", None, false)?;
    let (blocked, _, _) = shot("covered", None, true)?;
    let (_, low, _) = shot("low", Some(0.75), false)?;
    let (_, high, _) = shot("high", Some(5.), false)?;
    let (_, _, last) = shot("repeat", None, false)?;
    let checks = [
        ("scattering", clear > 16.),
        ("shelter", blocked < 1.),
        ("repeat", first == last),
        (
            "contrast",
            ["low", "high"]
                .iter()
                .all(|&s| report["samples"][s]["range"].as_f64().unwrap() > 25.),
        ),
        ("penumbra", low >= 1 && high >= low + 4),
    ];
    for (name, ok) in checks {
        report["checks"][name] = json!(ok);
    }
    let ok = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(ok);
    writeln!(fs::File::create_new(path.join("sun.json"))?, "{report}")?;
    println!("{report}");
    ensure!(ok, "Directional light checks failed");
    Ok(())
}

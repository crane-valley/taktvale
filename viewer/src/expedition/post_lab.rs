use crate::{
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    hud::Hud,
    lighting::{self, Bounce, Post},
    math::*,
    mesh::{GLOW, Mesh},
};
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

fn bench() -> Mesh {
    let mut m = Mesh::default();
    m.sky();
    m.block(V(0., -0.15, 0.), V(22., 0.3, 22.), 0x68819c, 19.);
    m.block(V(0., 3., -2.), V(22., 9., 0.16), 0x233651, 19.);
    m.block(V(-1.1, 0.78, 0.), V(1.2, 1.56, 1.2), 0xaea791, 19.);
    m
}

fn mean(pixels: &[u8], (x, y): (usize, usize)) -> f64 {
    let mut total = 0u32;
    for y in y - 2..=y + 2 {
        for x in x - 2..=x + 2 {
            let start = (y * W as usize + x) * 4;
            total += pixels[start..start + 3]
                .iter()
                .map(|&v| u32::from(v))
                .sum::<u32>();
        }
    }
    f64::from(total) / 75.
}

pub fn run(path: &Path) -> Result<()> {
    let look = lighting::get();
    ensure!(
        look.finish() != Post::Off && look.bounce() != Bounce::Only && !look.clean,
        "Run post-lab with --post on, the HUD and ordinary colour rendering"
    );
    let mut gpu = pollster::block_on(Gpu::new(None, &bench()))?;
    let mut overlay = Hud(vec![]);
    overlay.rect(20., 20., 36., 30., 0x3f60ff, 1.);
    let eye = V(0., 3.6, 6.);
    let forward = (V(0., 0.92, 0.) - eye).unit();
    let lens = Lens {
        eye,
        forward,
        right: X,
        up: X.cross(forward),
        aspect: W as f32 / H as f32,
        focal: 1.84,
    };
    let project = |point| {
        let (x, y) = lens.project(point).expect("visible patch");
        ((x * W as f32) as usize, (y * H as f32) as usize)
    };
    let lamp = V(1., 1.4, 0.);
    let probes = [
        project(V(-1.1, 0., 0.69)),
        project(V(-1.1, 0., 1.73)),
        project(lamp + X * 0.25),
        project(lamp + X * 0.89),
        (35, 35),
    ];
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "bytes":gpu.post_bytes(),"size":[W,H],"patch":[5,5],"centres":probes,
        "labels":["contact","open","halo","distant","hud"]});
    let mut shot =
        |name: &str, post: Post, mode: Mode, screen: bool| -> Result<([f64; 5], String)> {
            gpu.post = post;
            let mut moving = Mesh::default();
            moving.block(lamp, V(0.36, 0.36, 0.13), 0xfff6e6, GLOW);
            if screen {
                moving.block(V(0.94, 1.54, 0.4), V(1.1, 1.1, 0.07), 0x131d32, 19.);
            }
            let pixels = gpu.pixels(&Frame {
                lens,
                focus: V::default(),
                seconds: 0.,
                mode,
                moving: &moving,
                overlay: &overlay.0,
            })?;
            let values = probes.map(|xy| mean(&pixels, xy));
            let digest = format!("{:x}", Sha256::digest(&pixels));
            capture::png(&path.join(format!("{name}.png")), &pixels)?;
            report["samples"][name] =
                json!({"means":values,"sha256":digest,"post":post.name(),"blocker":screen});
            Ok((values, digest))
        };
    let (raw, _) = shot("direct", Post::Off, Mode::Colour, false)?;
    let (both, first) = shot("composite", Post::On, Mode::Colour, false)?;
    let (ao, _) = shot("occlusion", Post::Occlusion, Mode::Colour, false)?;
    let (bloom, _) = shot("bloom", Post::Bloom, Mode::Colour, false)?;
    let (blocked, _) = shot("blocked", Post::Bloom, Mode::Colour, true)?;
    let (_, z0) = shot("depth", Post::Off, Mode::Depth, true)?;
    let (_, z1) = shot("depth-on", Post::On, Mode::Depth, true)?;
    let (_, last) = shot("repeat", Post::On, Mode::Colour, false)?;
    let checks = [
        ("contact", ao[0] + 9. < ao[1] && ao[1] > 248.),
        ("halo", bloom[2] > 12. && bloom[3] < 2.),
        ("occluded", blocked[2] < 2.),
        ("ambient_applied", both[0] + 1. < raw[0]),
        ("highlight_applied", both[2] > raw[2] + 2.),
        (
            "hud",
            raw[4] > 100. && [both, ao, bloom, blocked].iter().all(|v| v[4] == raw[4]),
        ),
        ("depth_bypass", z0 == z1),
        ("repeat", first == last),
    ];
    for (name, ok) in checks {
        report["checks"][name] = json!(ok);
    }
    let accepted = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(accepted);
    writeln!(fs::File::create_new(path.join("post.json"))?, "{report}")?;
    println!("{report}");
    ensure!(accepted, "Post processing checks failed");
    Ok(())
}

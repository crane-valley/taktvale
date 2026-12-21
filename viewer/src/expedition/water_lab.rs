use crate::{
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting::{self, Bounce, Post, Reflections},
    math::*,
    mesh::{GLOW, Mesh, STONE, WATER},
};
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

const RIGHT: V = V(1.55, 2.3, -2.);
const LEFT: V = V(-1.55, 2.3, -2.);

fn mean(pixels: &[u8], (x, y): (usize, usize)) -> [f64; 3] {
    let mut total = [0u32; 3];
    for y in y - 4..=y + 4 {
        for x in x - 4..=x + 4 {
            let start = (y * W as usize + x) * 4;
            for i in 0..3 {
                total[i] += u32::from(pixels[start + i]);
            }
        }
    }
    total.map(|v| f64::from(v) / 81.)
}

#[derive(Clone, Copy, Default)]
struct Props {
    panel: Option<(V, u32, f32)>,
    shutter: bool,
    submerged: bool,
    lamp: bool,
    seconds: f32,
}
impl Props {
    fn scene(self) -> Mesh {
        let mut m = Mesh::default();
        if let Some((p, colour, kind)) = self.panel {
            m.block(p, V(1.48, 1.34, 0.09), colour, kind);
            if self.lamp {
                m.light(p + Z * 0.66, 2.6, 0xf98325, 8.);
            }
        }
        if self.shutter {
            m.block(V(1.11, 1.28, 0.), V(1.92, 1.68, 0.13), 0x030506, STONE);
        }
        if self.submerged {
            m.block(V(0.31, -0.58, 3.6), V(0.62, 0.65, 0.14), 0x002aff, GLOW);
        }
        m
    }
}
pub fn run(path: &Path) -> Result<()> {
    ensure!(
        lighting::get().bounce() == Bounce::On
            && lighting::get().specular() != Reflections::Off
            && lighting::get().light == 0
            && lighting::get().planar != Some(false),
        "Use daylight with reflections and planar water"
    );
    let mut world = Mesh {
        pond: Some(0.),
        ..Mesh::default()
    };
    world.sky();
    world.quad(
        [
            V(-13., 0., -7.),
            V(13., 0., -7.),
            V(13., 0., 8.),
            V(-13., 0., 8.),
        ],
        Y,
        0x317c94,
        WATER,
    );
    world.block(V(0., 3.1, -5.), V(24., 8., 0.22), 0x061015, STONE);
    let mut gpu = pollster::block_on(Gpu::new(None, &world))?;
    gpu.post = Post::Off;
    let forward = V(0., -0.4, -1.).unit();
    let lens = Lens {
        eye: V(0., 1.3, 5.),
        forward,
        right: X,
        up: X.cross(forward),
        aspect: W as f32 / H as f32,
        focal: 2.47,
    };
    let centres = [RIGHT, LEFT, RIGHT + X * 1.24].map(|p| {
        let (x, y) = lens.project(V(p.0, -p.1, p.2)).unwrap();
        ((x * W as f32) as usize, (y * H as f32) as usize)
    });
    ensure!(
        lens.project(RIGHT - Y * 0.67 - Z * 0.045).unwrap().1 < 0.,
        "Panel in primary view"
    );
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"gpu":gpu.info.name,"driver":gpu.info.driver_info,"size":[W,H],"water":gpu.water_view(),
        "centres":centres,"patch":[9,9],"lens":lens.record(),"labels":["right","left","edge"],
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes()))});
    let mut shot = |name: &str,
                    props: Props,
                    effect: Reflections,
                    mode: Mode|
     -> Result<([[f64; 3]; 3], String)> {
        gpu.reflections = effect;
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: V::default(),
            seconds: props.seconds,
            mode,
            moving: &props.scene(),
            overlay: &[],
        })?;
        let values = centres.map(|p| mean(&pixels, p));
        let hash = format!("{:x}", Sha256::digest(&pixels));
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"rgb":values,"hash":hash,"mode":format!("{mode:?}"),"reflections":effect.name(),"seconds":props.seconds});
        Ok((values, hash))
    };
    use Mode::{Colour, Contact, Depth};
    use Reflections::{Off, On, Only};
    let clear = Props::default();
    let red = Props {
        panel: Some((RIGHT, 0xfc1633, GLOW)),
        ..clear
    };
    let blue = Props {
        panel: Some((LEFT, 0x0a37f9, GLOW)),
        ..clear
    };
    let grey = Props {
        panel: Some((RIGHT, 0x828282, STONE)),
        ..clear
    };
    let (background, empty) = shot("empty", clear, Only, Colour)?;
    let (right, first) = shot("right", red, Only, Colour)?;
    let (left, _) = shot("left", blue, Only, Colour)?;
    let (blocked, _) = shot(
        "blocked",
        Props {
            shutter: true,
            ..red
        },
        Only,
        Colour,
    )?;
    let (clipped, _) = shot(
        "submerged",
        Props {
            submerged: true,
            ..red
        },
        Only,
        Colour,
    )?;
    let (dark, _) = shot("unlit", grey, Only, Colour)?;
    let (lit, _) = shot("lit", Props { lamp: true, ..grey }, Only, Colour)?;
    let (animated, wave) = shot(
        "wave",
        Props {
            seconds: 1.31,
            ..red
        },
        Only,
        Colour,
    )?;
    let (composite, _) = shot("full", red, On, Colour)?;
    let (off, _) = shot("off", red, Off, Colour)?;
    let (_, depth) = shot("depth", red, On, Depth)?;
    let (_, base) = shot("depth-off", red, Off, Depth)?;
    let (_, contact) = shot("contact", red, On, Contact)?;
    let (_, control) = shot("contact-off", red, Off, Contact)?;
    let (_, returned) = shot("removed", clear, Only, Colour)?;
    let (_, last) = shot("repeat", red, Only, Colour)?;
    let checks = [
        (
            "offscreen",
            right[0][0] > 165. && right[0][0] > right[0][2] + 90. && right[1][0] < 67.,
        ),
        (
            "moved",
            left[1][2] > 165. && left[1][2] > left[1][0] + 90. && left[0][2] < 70.,
        ),
        ("edge", right[2][0] < 60. && background[0][0] < 60.),
        ("occluded", blocked[0][0] + 100. < right[0][0]),
        (
            "underwater_clip",
            (clipped[0][0] - right[0][0]).abs() < 3. && clipped[0][0] > clipped[0][2] + 90.,
        ),
        ("local_light", lit[0][0] > dark[0][0] + 19.),
        ("ripples", wave != first && animated[0][0] > 165.),
        ("visible", composite[0][0] > off[0][0] + 45.),
        ("depth", depth == base),
        ("contact", contact == control),
        ("removed", empty == returned),
        ("repeat", first == last),
    ];
    for (key, pass) in checks {
        report["checks"][key] = json!(pass);
    }
    let pass = checks.iter().all(|(_, passed)| *passed);
    report["pass"] = json!(pass);
    writeln!(fs::File::create_new(path.join("water.json"))?, "{report}")?;
    println!("{report}");
    ensure!(pass, "Water checks failed");
    Ok(())
}

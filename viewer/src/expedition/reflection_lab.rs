use crate::{
    capture,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting::{self, Bounce, Post, Reflections},
    math::*,
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

const EYE: V = V(0., 1., 3.);
const DEPTH: f32 = 5.5;
const OFFSET: f32 = 2.;
const POLISHED: f32 = 25.;
const SATIN: f32 = 26.;

#[derive(Copy, Clone, Default)]
struct Props {
    panel: Option<(f32, u32)>,
    shutter: bool,
    rough: bool,
    lamp: bool,
    far: bool,
}
impl Props {
    fn scene(self) -> Mesh {
        let mut m = Mesh::default();
        m.quad(
            [
                V(-2.7, -0.6, 0.),
                V(2.7, -0.6, 0.),
                V(2.7, 2.6, 0.),
                V(-2.7, 2.6, 0.),
            ],
            Z,
            0x52667b,
            if self.rough { SATIN } else { POLISHED },
        );
        if let Some((x, colour)) = self.panel {
            let scale = if self.far { 4. } else { 1. };
            let z = if self.far {
                (DEPTH + EYE.2) * scale - EYE.2
            } else {
                DEPTH
            };
            let p = V(x * scale, 1., z);
            m.block(p, V(1.3, 1.55, 0.84) * scale, colour, 0.);
            if self.lamp {
                m.light(p - Z * 1.32, 2.2, 0xff782b, 6.);
            }
        }
        if self.shutter {
            m.block(V(1.62, 1., 3.9), V(1.73, 2., 0.39), 0x06090c, 0.);
        }
        m
    }
}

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
pub fn run(path: &Path) -> Result<()> {
    ensure!(
        lighting::get().levels() == 3
            && lighting::get().bounce() == Bounce::On
            && lighting::get().light == 0,
        "Use daylight with all three grids enabled"
    );
    let mut stage = Mesh::default();
    stage.sky();
    let mut gpu = pollster::block_on(Gpu::new(None, &stage))?;
    gpu.post = Post::Off;
    let lens = Lens {
        eye: EYE,
        forward: -Z,
        right: X,
        up: Y,
        aspect: W as f32 / H as f32,
        focal: 2.3,
    };
    let centres = [OFFSET, -OFFSET, 0., OFFSET - 1.13].map(|x| {
        let (u, v) = lens
            .project(V(x, 1., -DEPTH))
            .expect("virtual image in view");
        ((u * W as f32) as usize, (v * H as f32) as usize)
    });
    ensure!(
        lens.project(V(OFFSET, 1., DEPTH)).is_none(),
        "Panel entered primary view"
    );
    fs::create_dir(path)?;
    let mut report = json!({"version":1,"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "shader":format!("{:x}",Sha256::digest(crate::gpu::SOURCE.as_bytes())),
        "field_bytes":gpu.field_bytes(),"size":[W,H],"patch":[9,9],"centres":centres,
        "labels":["right","left","centre","edge"],"lens":lens.record()});
    let mut shot = |name: &str,
                    props: Props,
                    reflections: Reflections,
                    levels: u8,
                    mode: Mode|
     -> Result<([[f64; 3]; 4], String)> {
        gpu.reflections = reflections;
        gpu.levels = levels;
        let pixels = gpu.pixels(&Frame {
            lens,
            focus: V::default(),
            seconds: 0.,
            mode,
            moving: &props.scene(),
            overlay: &[],
        })?;
        let means = centres.map(|xy| mean(&pixels, xy));
        let hash = format!("{:x}", Sha256::digest(&pixels));
        capture::png(&path.join(format!("{name}.png")), &pixels)?;
        report["samples"][name] = json!({"means":means,"sha256":hash,"grids":levels,"reflections":reflections.name(),
            "panel":props.panel,"shutter":props.shutter,"lamp":props.lamp,"rough":props.rough,"far":props.far,"mode":format!("{mode:?}")});
        Ok((means, hash))
    };
    use Mode::{Colour, Depth};
    use Reflections::{Off, On, Only};
    let clear = Props::default();
    let red = Props {
        panel: Some((OFFSET, 0xff1712)),
        ..clear
    };
    let blue = Props {
        panel: Some((-OFFSET, 0x093cff)),
        ..clear
    };
    let grey = Props {
        panel: Some((OFFSET, 0x989898)),
        ..clear
    };
    let far = Props { far: true, ..red };
    let (dark, empty) = shot("empty", clear, Only, 3, Colour)?;
    let (right, first) = shot("right", red, Only, 3, Colour)?;
    let (left, _) = shot("left", blue, Only, 3, Colour)?;
    let (blocked, _) = shot(
        "shutter",
        Props {
            shutter: true,
            ..red
        },
        Only,
        3,
        Colour,
    )?;
    let (diffuse, _) = shot("satin", Props { rough: true, ..red }, Only, 3, Colour)?;
    let (base, _) = shot("unlit", grey, Only, 3, Colour)?;
    let (lit, _) = shot("lit", Props { lamp: true, ..grey }, Only, 3, Colour)?;
    let (limited, _) = shot("limited", far, Only, 2, Colour)?;
    let (extended, _) = shot("extended", far, Only, 3, Colour)?;
    let (full, _) = shot("composite", red, On, 3, Colour)?;
    let (flat, _) = shot("off", red, Off, 3, Colour)?;
    let (_, depth) = shot("depth", red, On, 3, Depth)?;
    let (_, reference) = shot("depth-off", red, Off, 3, Depth)?;
    let (_, removed) = shot("removed", clear, Only, 3, Colour)?;
    let (_, last) = shot("repeat", red, Only, 3, Colour)?;
    let checks = [
        ("dark", dark[0][0] < 3. && dark[1][2] < 3.),
        (
            "offscreen",
            right[0][0] > 96. && right[0][0] > right[0][2] + 64. && right[1][0] < 8.,
        ),
        (
            "moved",
            left[1][2] > 96. && left[1][2] > left[1][0] + 64. && left[0][0] < 8.,
        ),
        ("blocked", blocked[0][0] < right[0][0] * 0.22),
        (
            "roughness",
            diffuse[0][0] < right[0][0] - 6. && diffuse[3][0] > right[3][0] + 4.,
        ),
        ("moving_light", lit[0][0] > base[0][0] + 12.),
        ("distant", limited[0][0] < 8. && extended[0][0] > 80.),
        ("composite", full[0][0] > flat[0][0] + 12.),
        ("depth_bypass", depth == reference),
        ("cleared", empty == removed),
        ("repeat", first == last),
    ];
    for (key, pass) in checks {
        report["checks"][key] = json!(pass);
    }
    let pass = checks.iter().all(|(_, ok)| *ok);
    report["pass"] = json!(pass);
    writeln!(
        fs::File::create_new(path.join("reflection.json"))?,
        "{report}"
    )?;
    println!("{report}");
    ensure!(pass, "Reflection checks failed");
    Ok(())
}

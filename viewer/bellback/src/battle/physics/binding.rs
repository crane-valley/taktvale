//! Map the segmented Warden drawing to proper rotations. The left limb meshes
//! are mirrored and modelled down their positive Y axis.
use crate::{
    dynamics::{Frame, Simulation, Spin, Vec3},
    math::{V, X, Y},
    rig::Draw,
};
use anyhow::{Context, Result, ensure};
use taktvale_compound::Rig;

const BONES: [&str; 12] = [
    "head",
    "left-arm",
    "left-forearm",
    "left-shin",
    "left-thigh",
    "mantle",
    "right-arm",
    "right-forearm",
    "right-shin",
    "right-thigh",
    "sabre",
    "torso",
];
pub(super) const COUNT: usize = BONES.len();
pub(super) const HEAD: usize = 0;
pub(super) const LEFT: usize = 1;
pub(super) const MANTLE: usize = 5;
pub(super) const RIGHT: usize = 6;
pub(super) const SABRE: usize = 10;
pub(super) const TORSO: usize = 11;
pub(super) const HEM: Vec3 = Vec3(0., -0.95, 0.244);

pub(super) fn metric(v: V) -> Vec3 {
    Vec3::from(v.array().map(f64::from))
}
pub(super) fn view(v: Vec3) -> V {
    V(v.0 as f32, v.1 as f32, v.2 as f32)
}

pub(super) struct Binding(&'static Rig);

impl Binding {
    pub(super) fn new(rig: &'static Rig) -> Result<Self> {
        ensure!(
            rig.indexed()
                .bodies
                .iter()
                .map(|b| b.bone.as_str())
                .eq(BONES),
            "Warden physics bone table changed"
        );
        Ok(Self(rig))
    }

    pub(super) fn start(&self, frames: &[Frame; COUNT]) -> Result<Simulation> {
        Simulation::new(self.0, frames).map_err(anyhow::Error::msg)
    }

    pub(super) fn targets(&self, draws: &[Draw]) -> Result<[Frame; COUNT]> {
        let mut frames = [Frame::default(); COUNT];
        let mut bound = [false; COUNT];
        let mut arm = LEFT;
        for draw in draws {
            let (i, segment) = match draw.name() {
                "tunic" => (TORSO, false),
                "mask" => (HEAD, false),
                "mantle" => (MANTLE, false),
                "trouser" => {
                    if bound[LEFT + 3] {
                        arm = RIGHT
                    }
                    (arm + 3, true)
                }
                "greave" => (arm + 2, true),
                "sleeve" => (arm, true),
                "gauntlet" => (arm + 1, true),
                "grip" => (SABRE, false),
                _ => continue,
            };
            let origin = draw.point(V::default());
            let mut x = metric(draw.point(X) - origin);
            let mut y = metric(draw.point(Y) - origin);
            if segment {
                if arm == LEFT {
                    x = -x
                }
                y = -y;
            }
            frames[i] = Frame {
                at: metric(origin),
                rotation: Spin::axes(x, y).context("Degenerate Warden bone")?,
            };
            bound[i] = true;
        }
        // An attack with zero blade reach omits both weapon draws.
        if !bound[SABRE] {
            let wrist = frames[RIGHT + 1];
            frames[SABRE] = Frame {
                at: wrist.point(Vec3(0., -0.24, 0.)),
                ..wrist
            };
            bound[SABRE] = true;
        }
        ensure!(bound.into_iter().all(|v| v), "Incomplete Warden pose");
        Ok(frames)
    }
}

fn axes(spin: Spin) -> [V; 3] {
    [Vec3::X, Vec3::Y, Vec3::Z].map(|a| view(spin.apply(a)))
}

fn mantle(draw: &mut Draw, body: Frame, cape: Frame) {
    // Rotate the shoulders less than the hem. The existing vertex weights
    // carry the remaining physical displacement without adding wind twice.
    let relative = (body.rotation.inverse() * cape.rotation).turn();
    let root = body.rotation * Spin::from_turn(relative * 0.42);
    let anchor = body.point(Vec3(0., 0.434, 0.137));
    draw.place(view(anchor), axes(root));
    draw.drape(view(cape.point(HEM) - anchor - root.apply(HEM)));
}

pub(super) fn dress(
    draws: &mut [Draw],
    f: &[Frame; COUNT],
    down: bool,
    rise: Option<&super::rise::Rise>,
) {
    let mut arm = LEFT;
    let mut legs = 0;
    for d in draws {
        if d.name() == "mantle" {
            mantle(d, f[TORSO], f[MANTLE]);
            continue;
        }
        if !down {
            continue;
        }
        if d.name() == "trouser" {
            if legs == 1 {
                arm = RIGHT
            }
            legs += 1;
        }
        let sign = if arm == LEFT { -1. } else { 1. };
        let (bone, offset, sx, sy) = match d.name() {
            "tunic" => (TORSO, 0., 1., 1.),
            "hat" => (HEAD, -0.006, 1., 1.),
            "mask" => (HEAD, 0., 1., 1.),
            "trouser" => (arm + 3, 0., sign, -0.354 / 0.348),
            "greave" => (arm + 2, 0., sign, -0.354 / 0.338),
            "boot" => (arm + 2, -0.354, 1., 1.),
            "sleeve" => (arm, 0., sign, -0.265 / 0.253),
            "gauntlet" => (arm + 1, 0., sign, -0.244 / 0.235),
            "glove" => (arm + 1, -0.244, sign, 1.),
            "grip" => (SABRE, 0., 1., 1.),
            "sabre" => (SABRE, 0.165, 1., 0.835),
            _ => continue,
        };
        if matches!(d.name(), "tunic" | "trouser" | "sleeve" | "gauntlet") {
            d.fold();
        }
        let index = usize::from(arm == RIGHT);
        let rotation = match (d.name(), rise) {
            ("boot", Some(r)) => r.boots[index],
            ("glove", Some(r)) => r.hands[index],
            _ => f[bone].rotation,
        };
        let [x, y, z] = axes(rotation);
        d.place(view(f[bone].point(Vec3::Y * offset)), [x * sx, y * sy, z]);
    }
}

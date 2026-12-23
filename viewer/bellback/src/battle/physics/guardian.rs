//! Carry the final two live poses across the lethal hit. Only retain the
//! small analytic samples until the player actually sees a defeat.
use super::{
    Landing, Settings,
    binding::{metric, view},
};
use crate::{
    battle::{
        beast::{self, Guardian},
        models::{Effect, FallenGuardian, MAX_HITSTOP, Presentation},
    },
    dynamics::{Drive, Environment, Frame, Simulation, Spin, Vec3},
    math::{V, X, Y, Z},
    mesh::Mesh,
    rig::Draw,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use taktvale_action::hunt::{ADVERSARY, Hunt, Zone};
use taktvale_compound::EmbeddedRig;

pub(super) const ASSET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bellback-fall.tvcp"));
static RIG: EmbeddedRig = EmbeddedRig::new(ASSET);
const BELL: usize = 0;
const HEAD: usize = 1;
const FIRST: usize = 2;
const LEGS: usize = 6;
const SHELL: usize = FIRST + 3 * LEGS;
const COUNT: usize = SHELL + 1;

#[derive(Default)]
pub(super) struct History {
    samples: Option<[Guardian; 2]>,
    pub(super) fall: Option<Fall>,
}

impl History {
    pub(super) fn advance(
        &mut self,
        hunt: &Hunt,
        presentation: Presentation<'_>,
        effects: &[Effect],
        settings: Settings,
    ) -> Result<()> {
        let state = hunt.state();
        let tick = state.tick.saturating_sub(1);
        if state.boss.hp != 0 {
            let delay = presentation.guardian_lag.min(MAX_HITSTOP);
            let sample = beast::sample(
                hunt,
                tick.saturating_sub(delay.into()),
                false,
                presentation.guardian,
            );
            self.samples = Some([self.samples.map_or(sample, |p| p[1]), sample]);
            self.fall = None;
            return Ok(());
        }
        if self.fall.is_none() {
            let pair = self
                .samples
                .take()
                .context("Missing last live guardian pose")?;
            let lethal = effects
                .iter()
                .rev()
                .find(|e| e.tick == tick && e.target == ADVERSARY);
            self.fall = Some(Fall::release(pair, lethal, settings, hunt)?);
        }
        self.fall.as_mut().unwrap().advance()
    }
}

// A render part can be mirrored, stretched, or rigidly mounted off centre.
// Retain its complete transform relative to the released bone.
struct Mount {
    part: Draw,
    bone: usize,
    origin: Vec3,
    axes: [Vec3; 3],
}

struct Sample {
    frames: [Frame; COUNT],
    parts: Vec<Mount>,
}

impl Sample {
    fn read(pose: Guardian) -> Result<Self> {
        let mut mesh = Mesh::default();
        pose.build(&mut mesh);
        let mut frames = [Frame::default(); COUNT];
        let mut parts = Vec::with_capacity(mesh.draws.len());
        let segments = ["shoulder", "shin", "claw"];
        let legs = segments.len() * LEGS;
        ensure!(mesh.draws.len() >= legs, "Incomplete guardian legs");
        let mut bound = [false; COUNT];
        for (i, part) in mesh.draws.into_iter().enumerate() {
            let at = part.point(V::default());
            let [x, y, z] = [X, Y, Z].map(|v| metric(part.point(v) - at));
            let at = metric(at);
            let (bone, primary) = if i < legs {
                ensure!(
                    part.name() == segments[i % segments.len()],
                    "Unexpected guardian leg segment"
                );
                (FIRST + i, true)
            } else {
                match part.name() {
                    "shell" => (SHELL, true),
                    "bell" => (BELL, true),
                    "tail" | "standard" => (SHELL, false),
                    "visor" => (HEAD, true),
                    "jaw" | "antler" | "cheek" => (HEAD, false),
                    name => anyhow::bail!("Unbound guardian part {name}"),
                }
            };
            ensure!(
                primary != bound[bone],
                "Misordered guardian part {}",
                part.name()
            );
            if primary {
                bound[bone] = true;
                frames[bone] = Frame {
                    at,
                    rotation: Spin::axes(x, y).context("Invalid guardian bone axes")?,
                };
            }
            let local = frames[bone];
            parts.push(Mount {
                part,
                bone,
                origin: local.local(at),
                axes: [x, y, z].map(|v| local.rotation.inverse().apply(v)),
            });
        }
        ensure!(
            bound.into_iter().all(|v| v) && parts.len() == 29,
            "Incomplete guardian rig"
        );
        Ok(Self { frames, parts })
    }
}

pub(super) struct Fall {
    pub(super) sim: Simulation,
    court: Environment,
    frames: [Frame; COUNT],
    parts: Vec<Mount>,
    ticks: u32,
    pub(super) ground: [Option<Landing>; 2],
}

impl Fall {
    fn release(
        [last, now]: [Guardian; 2],
        lethal: Option<&Effect>,
        settings: Settings,
        hunt: &Hunt,
    ) -> Result<Self> {
        let rig = RIG.get().map_err(anyhow::Error::msg)?;
        let expected = [
            "bell",
            "crown",
            "left-aft-arm",
            "left-aft-shin",
            "left-aft-toe",
            "left-centre-arm",
            "left-centre-shin",
            "left-centre-toe",
            "left-front-arm",
            "left-front-shin",
            "left-front-toe",
            "right-aft-arm",
            "right-aft-shin",
            "right-aft-toe",
            "right-centre-arm",
            "right-centre-shin",
            "right-centre-toe",
            "right-front-arm",
            "right-front-shin",
            "right-front-toe",
            "shell",
        ];
        ensure!(
            rig.indexed()
                .bodies
                .iter()
                .map(|b| b.bone.as_str())
                .eq(expected),
            "Guardian physics bone table changed"
        );
        let previous = Sample::read(last)?;
        let Sample { frames, parts } = Sample::read(now)?;
        let mut sim =
            Simulation::release(rig, &previous.frames, &frames).map_err(anyhow::Error::msg)?;
        if let Some(fx) = lethal {
            let hit = metric(fx.contact.point);
            let bone = if fx.contact.zone == Zone::Crown {
                HEAD
            } else {
                SHELL
            };
            let axis = frames[bone].at - hit;
            let push = Vec3(axis.0, 0., axis.2).unit();
            let weight = f64::from(settings.impulse_percent) * 0.01;
            let impulse =
                (push * 405. - Vec3::Y * 375.) * weight * if bone == HEAD { 0.54 } else { 1. };
            sim.impulse(bone, hit, impulse)
                .map_err(anyhow::Error::msg)?;
        }
        // The host stops advancing the team after a defeat. Keep the
        // standing capsules fixed until departure or a fresh round.
        let mut court = Environment::default();
        for m in hunt.state().members.iter().filter(|m| m.hp > 0) {
            court
                .stand(
                    taktvale_action::hunt::guardian::traveler(m.body.feet().world()),
                    [0; 3],
                )
                .map_err(anyhow::Error::msg)?;
        }
        Ok(Self {
            sim,
            court,
            frames,
            parts,
            ticks: 0,
            ground: [None; 2],
        })
    }

    fn advance(&mut self) -> Result<()> {
        self.sim.tension(SHELL, BELL, 2650., 375.);
        self.sim
            .tick(&[Drive::Free; COUNT], &self.court)
            .map_err(anyhow::Error::msg)?;
        self.ticks += 1;
        for (record, bone) in self.ground.iter_mut().zip([HEAD, SHELL]) {
            if let Some(effect) = record {
                effect.age += 1;
            } else if let Some(contact) = self.sim.support(bone) {
                *record = Some(Landing {
                    at: view(Vec3(contact.0, 0., contact.2)),
                    age: 0,
                    seed: 0xd824_3b9a ^ self.ticks ^ ((bone as u32) << 12),
                    strength: if bone == HEAD { 1.2 } else { 1.6 },
                });
            }
        }
        for (f, pose) in self.frames.iter_mut().zip(self.sim.poses()) {
            *f = pose;
        }
        Ok(())
    }

    pub(super) fn sight_points(&self) -> [V; 3] {
        [HEAD, SHELL, BELL].map(|i| view(self.frames[i].at))
    }

    pub(super) fn describe(&self) -> Value {
        let [shell, head, bell] = [SHELL, HEAD, BELL].map(|i| self.frames[i]);
        let feet: [[f64; 3]; LEGS] =
            std::array::from_fn(|i| self.frames[FIRST + 3 * i + 2].at.array());
        json!({
            "ticks": self.ticks, "bodies": COUNT,
            "shell_m":shell.at.array(),"head_m":head.at.array(),"bell_m":bell.at.array(),
            "bell_deg":(shell.rotation.inverse()*bell.rotation).turn().array().map(f64::to_degrees),
            "feet_m":feet,
            "touchdown_ticks":self.ground.map(|s|s.map(|p|self.ticks-p.age)),
            "contacts":self.sim.contact_count(),"lowest_m":self.sim.lowest_point(),
            "max_joint_gap_mm":self.sim.joint_error()*1000.,
        })
    }
}

impl FallenGuardian for Fall {
    fn draw(&self, mesh: &mut Mesh) {
        let shell = view(self.frames[SHELL].at);
        mesh.taper(
            shell,
            view(self.frames[HEAD].at),
            [1.03, 0.694],
            16,
            0x193340,
            24.,
        );
        mesh.feet.push((V(shell.0, 0., shell.2), 2.743));
        for part in &self.parts {
            let frame = self.frames[part.bone];
            let origin = view(frame.point(part.origin));
            let axes = part.axes.map(|v| view(frame.rotation.apply(v)));
            let settle = 1. - (self.ticks as f32 / 32.).min(1.);
            let mut draw = Draw::new(part.part.name(), origin, axes, beast::SPENT)
                .flex(part.part.flex_offset() * settle);
            if draw.name() == "cheek" {
                draw.fold()
            }
            mesh.draws.push(draw);
            if part.part.name() == "claw" && origin.1 < 0.35 {
                mesh.feet.push((V(origin.0, 0., origin.2), 0.598));
            }
        }
    }
}

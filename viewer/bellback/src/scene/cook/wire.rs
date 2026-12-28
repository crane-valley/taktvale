//! TVVIEW01 has fixed-width little-endian scalars and bounded, counted rows.
//! The encoder only sees checked authoring data. No Rust layout crosses the file boundary.
use super::super::{Camera, Event, Focus, Landmark, Light, Scene, Shot, landmark::Target};
use crate::{
    impact,
    motion::{Key, Phase, Score},
    take::AttackMoment,
};
use anyhow::{Context, Result, bail, ensure};
use taktvale_action::hunt::Pattern;
use taktvale_bellback::{
    battle::{kinetics, physics},
    journey::pickup,
    landmarks::{Form, Paint, Signal, SignalEvent},
};

const MAGIC: &[u8] = super::FORMAT.as_bytes();
pub(super) const LIMIT: usize = 4096;
const EXPEDITION: u8 = 1;
const INDICATORS: u8 = 2;
const PICKUP: u8 = 4;
const GUARDIAN: u8 = 8;
const FIGHTERS: u8 = 16;
const IMPACT: u8 = 32;
const DYNAMICS: u8 = 64;

// Match both ways so new variants cannot silently change an existing tag.
trait Tag: Sized {
    fn tag(self) -> u8;
    fn read(tag: u8) -> Result<Self>;
}

macro_rules! tags {
    ($ty:ty, $($tag:literal => $variant:ident),+ $(,)?) => {
        impl Tag for $ty {
            fn tag(self) -> u8 {
                match self { $(Self::$variant => $tag),+ }
            }
            fn read(tag: u8) -> Result<Self> {
                match tag {
                    $($tag => Ok(Self::$variant),)+
                    _ => bail!("Invalid {} tag {tag}", stringify!($ty)),
                }
            }
        }
    };
}

tags!(Pattern, 0 => Sweep, 1 => Crash, 2 => Ripple);
tags!(Phase, 0 => Windup, 1 => Active, 2 => Recovery);
tags!(AttackMoment, 0 => Cast, 1 => Active, 2 => Hit);
tags!(Form, 0 => Lighthouse, 1 => Windmill);
tags!(Paint, 0 => Vermilion, 1 => Jade, 2 => Indigo, 3 => Ochre);
tags!(SignalEvent, 1 => Forge, 2 => Fire, 3 => Entry, 4 => Defeat, 5 => Return, 6 => Delivery, 7 => Freeze);

// Event 24 also carries a move slot, attack pattern and moment.
const EVENTS: [Event; 24] = [
    Event::Departure,
    Event::Gather,
    Event::Forge,
    Event::Fire,
    Event::Rally,
    Event::Return,
    Event::Delivery,
    Event::Freeze,
    Event::End,
    Event::Entry,
    Event::Swing,
    Event::Dodge,
    Event::Jump,
    Event::Contact,
    Event::Sweep,
    Event::Crash,
    Event::Ripple,
    Event::PhaseOne,
    Event::PhaseTwo,
    Event::PhaseThree,
    Event::PhaseFour,
    Event::Hurt,
    Event::Defeat,
    Event::Last,
];

fn put_name(out: &mut Vec<u8>, name: &str) -> Result<()> {
    out.push(u8::try_from(name.len())?);
    out.extend_from_slice(name.as_bytes());
    Ok(())
}

fn put_camera(out: &mut Vec<u8>, camera: Camera, marks: &[Landmark]) -> Result<()> {
    out.push(match camera.focus {
        Focus::Court => 0,
        Focus::Guardian => 1,
        Focus::Player => 2,
        Focus::Pair => 3,
        Focus::Event => 4,
        Focus::Landmark(target) => {
            let index = marks
                .iter()
                .position(|l| l.id == target.id())
                .context("Unknown landmark")?;
            u8::try_from(index + 5)?
        }
    });
    for x in [
        camera.azimuth,
        camera.elevation,
        camera.distance,
        camera.height,
        camera.fov,
    ] {
        out.extend(x.to_le_bytes());
    }
    Ok(())
}

pub(super) fn encode(scene: &Scene) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(512);
    out.extend(MAGIC);
    let flags = [
        (scene.expedition, EXPEDITION),
        (scene.indicators, INDICATORS),
        (scene.pickup.is_some(), PICKUP),
        (scene.guardian_motion.is_some(), GUARDIAN),
        (scene.fighter_motion.is_some(), FIGHTERS),
        (scene.impact.is_some(), IMPACT),
        (scene.dynamics.is_some(), DYNAMICS),
    ]
    .into_iter()
    .fold(0, |bits, (on, bit)| if on { bits | bit } else { bits });
    out.push(flags);
    for dim in scene.size {
        out.extend(u16::try_from(dim)?.to_le_bytes());
    }
    out.extend([u8::try_from(scene.fps)?, u8::try_from(scene.samples)?]);
    out.extend(u16::try_from(scene.shadow_size)?.to_le_bytes());
    out.push(u8::try_from(scene.seat)?);
    out.extend(scene.leaves.to_le_bytes());
    out.push(u8::try_from(scene.sparks)?);
    put_camera(&mut out, scene.camera, &scene.landmarks)?;
    let light = scene.lighting;
    for values in [
        light.toward_sun,
        light.sunlight,
        light.sky,
        light.ground,
        light.mist,
    ] {
        for value in values {
            out.extend(value.to_le_bytes());
        }
    }
    out.extend(light.density.to_le_bytes());
    if let Some(style) = scene.pickup {
        out.extend(style.approach_m.to_le_bytes());
        out.extend(style.crouch_m.to_le_bytes());
        out.extend([
            u8::try_from(style.lift_ticks)?,
            u8::try_from(style.stow_ticks)?,
        ]);
    }
    if let Some(score) = &scene.guardian_motion {
        for keys in [&score.sweep, &score.crash, &score.ripple] {
            out.push(u8::try_from(keys.len())?);
            for key in keys {
                out.extend([key.phase.tag(), key.percent]);
                for value in [
                    key.turn_deg,
                    key.pitch_deg,
                    key.jaw_deg,
                    key.bell_deg,
                    key.lift_percent,
                ] {
                    out.extend(i8::try_from(value)?.to_le_bytes());
                }
            }
        }
    }
    if let Some(style) = scene.fighter_motion {
        out.extend([style.attack_percent, style.reaction_percent]);
    }
    if let Some(style) = scene.impact {
        out.extend([
            style.hitstop_ticks,
            style.mantle_percent,
            style.plume_percent,
            style.dust_percent,
        ]);
    }
    if let Some(style) = scene.dynamics {
        out.extend([
            u8::try_from(style.impulse_percent)?,
            u8::try_from(style.wind_percent)?,
        ]);
    }
    out.push(u8::try_from(scene.landmarks.len())?);
    for mark in &scene.landmarks {
        put_name(&mut out, &mark.id)?;
        out.extend(mark.land_seed.to_le_bytes());
        for cell in mark.at {
            out.extend(cell.to_le_bytes());
        }
        out.extend([mark.form.tag(), mark.paint.tag()]);
        out.extend(mark.yaw_degrees.to_le_bytes());
        if let Some(signal) = mark.signal {
            out.push(signal.on.tag());
            out.extend(signal.delay_ticks.to_le_bytes());
            out.extend(signal.rise_ticks.to_le_bytes());
        } else {
            out.push(0);
        }
    }
    out.push(u8::try_from(scene.shots.len())?);
    for shot in &scene.shots {
        put_name(&mut out, &shot.id)?;
        if let Event::Guardian { slot, kind, when } = shot.event {
            out.extend([24, slot, kind.tag(), when.tag()]);
        } else {
            let index = EVENTS
                .iter()
                .position(|&event| event == shot.event)
                .context("Unsupported event")?;
            out.push(u8::try_from(index)?);
        }
        out.extend(i16::try_from(shot.shift)?.to_le_bytes());
        put_camera(&mut out, shot.camera, &scene.landmarks)?;
    }
    ensure!(out.len() <= LIMIT, "View exceeds 4 KiB");
    Ok(out)
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk().context("Truncated view")?;
        self.0 = rest;
        Ok(*head)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn short(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn float(&mut self) -> Result<f32> {
        let value = f32::from_le_bytes(self.array()?);
        ensure!(value.is_finite(), "Non-finite view field");
        Ok(value)
    }

    fn color(&mut self) -> Result<[f32; 3]> {
        Ok([self.float()?, self.float()?, self.float()?])
    }

    fn name(&mut self) -> Result<String> {
        let len = usize::from(self.byte()?);
        ensure!((1..=28).contains(&len), "Invalid view name length");
        let name = self.0.split_off(..len).context("Truncated view name")?;
        Ok(str::from_utf8(name)?.to_owned())
    }

    fn rows<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let count = self.byte()?;
        ensure!(count <= 16, "Invalid view count");
        let mut rows = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            rows.push(read(self)?);
        }
        Ok(rows)
    }

    fn camera(&mut self, marks: &[Landmark]) -> Result<Camera> {
        let focus = match self.byte()? {
            0 => Focus::Court,
            1 => Focus::Guardian,
            2 => Focus::Player,
            3 => Focus::Pair,
            4 => Focus::Event,
            tag => {
                let mark = marks
                    .get(usize::from(tag - 5))
                    .context("Invalid landmark index")?;
                Focus::Landmark(Target::from_id(&mark.id).map_err(anyhow::Error::msg)?)
            }
        };
        Ok(Camera {
            focus,
            subject: None,
            azimuth: self.float()?,
            elevation: self.float()?,
            distance: self.float()?,
            height: self.float()?,
            fov: self.float()?,
        })
    }

    fn key(&mut self) -> Result<Key> {
        let phase = Phase::read(self.byte()?)?;
        let percent = self.byte()?;
        let [turn_deg, pitch_deg, jaw_deg, bell_deg, lift_percent] =
            self.array::<5>()?.map(|v| i16::from(v as i8));
        Ok(Key {
            phase,
            percent,
            turn_deg,
            pitch_deg,
            jaw_deg,
            bell_deg,
            lift_percent,
        })
    }

    fn mark(&mut self) -> Result<Landmark> {
        Ok(Landmark {
            id: self.name()?,
            land_seed: u32::from_le_bytes(self.array()?),
            at: [
                i32::from_le_bytes(self.array()?),
                i32::from_le_bytes(self.array()?),
            ],
            form: Form::read(self.byte()?)?,
            paint: Paint::read(self.byte()?)?,
            yaw_degrees: i16::from_le_bytes(self.array()?),
            signal: match self.byte()? {
                0 => None,
                tag => Some(Signal {
                    on: SignalEvent::read(tag)?,
                    delay_ticks: self.short()?,
                    rise_ticks: self.short()?,
                }),
            },
        })
    }

    fn shot(&mut self, marks: &[Landmark]) -> Result<Shot> {
        let id = self.name()?;
        let event = match self.byte()? {
            24 => Event::Guardian {
                slot: self.byte()?,
                kind: Pattern::read(self.byte()?)?,
                when: AttackMoment::read(self.byte()?)?,
            },
            tag => *EVENTS.get(usize::from(tag)).context("Unknown shot event")?,
        };
        Ok(Shot {
            id,
            event,
            shift: i32::from(i16::from_le_bytes(self.array()?)),
            camera: self.camera(marks)?,
        })
    }
}

pub(super) fn decode(data: &[u8]) -> Result<Scene> {
    ensure!(data.len() <= LIMIT, "View exceeds 4 KiB");
    let mut r = Reader(data.strip_prefix(MAGIC).context("Expected TVVIEW01")?);
    let flags = r.byte()?;
    ensure!(flags & 128 == 0, "Unknown view flags");
    let size = [u32::from(r.short()?), u32::from(r.short()?)];
    let fps = u16::from(r.byte()?);
    let samples = u32::from(r.byte()?);
    let shadow_size = u32::from(r.short()?);
    let seat = usize::from(r.byte()?);
    let leaves = r.short()?;
    let sparks = u16::from(r.byte()?);
    let camera = r.camera(&[])?;
    let lighting = Light {
        toward_sun: r.color()?,
        sunlight: r.color()?,
        sky: r.color()?,
        ground: r.color()?,
        mist: r.color()?,
        density: r.float()?,
    };
    let pickup = if flags & PICKUP != 0 {
        Some(pickup::Style {
            approach_m: r.float()?,
            crouch_m: r.float()?,
            lift_ticks: u32::from(r.byte()?),
            stow_ticks: u32::from(r.byte()?),
        })
    } else {
        None
    };
    let guardian_motion = if flags & GUARDIAN != 0 {
        Some(Score {
            sweep: r.rows(Reader::key)?,
            crash: r.rows(Reader::key)?,
            ripple: r.rows(Reader::key)?,
        })
    } else {
        None
    };
    let fighter_motion = if flags & FIGHTERS != 0 {
        Some(kinetics::Style {
            attack_percent: r.byte()?,
            reaction_percent: r.byte()?,
        })
    } else {
        None
    };
    let impact = if flags & IMPACT != 0 {
        Some(impact::Style {
            hitstop_ticks: r.byte()?,
            mantle_percent: r.byte()?,
            plume_percent: r.byte()?,
            dust_percent: r.byte()?,
        })
    } else {
        None
    };
    let dynamics = if flags & DYNAMICS != 0 {
        Some(physics::Settings {
            impulse_percent: u16::from(r.byte()?),
            wind_percent: u16::from(r.byte()?),
        })
    } else {
        None
    };
    let landmarks = r.rows(Reader::mark)?;
    let shots = r.rows(|r| r.shot(&landmarks))?;
    ensure!(r.0.is_empty(), "Trailing view bytes");
    Scene::checked(Scene {
        format: 1,
        expedition: flags & EXPEDITION != 0,
        indicators: flags & INDICATORS != 0,
        size,
        fps,
        samples,
        shadow_size,
        seat,
        leaves,
        sparks,
        camera,
        lighting,
        pickup,
        guardian_motion,
        fighter_motion,
        impact,
        dynamics,
        landmarks,
        shots,
    })
}

use crate::{math::V, mesh::Mesh};
use anyhow::{Result, bail};
use std::sync::OnceLock;

const LAMPS: usize = 24;
const FEET: usize = 12;
pub const BYTES: u64 = (8 + 2 + 3 * LAMPS as u64 + FEET as u64) * 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Bounce {
    Off,
    On,
    Only,
}
impl Bounce {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Only,
            Self::Only => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Post {
    Off,
    On,
    Occlusion,
    Bloom,
    Shafts,
}
impl Post {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Occlusion,
            Self::Occlusion => Self::Bloom,
            Self::Bloom => Self::Shafts,
            Self::Shafts => Self::Off,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Occlusion => "ao",
            Self::Bloom => "bloom",
            Self::Shafts => "shafts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Reflections {
    Off,
    On,
    Only,
}
impl Reflections {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Only,
            Self::Only => Self::Off,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Only => "only",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub wind: crate::wind::Weather,
    pub light: u8,
    pub clean: bool,
    pub lean: bool,
    pub gi: Option<Bounce>,
    pub bounces: Option<u8>,
    pub levels: Option<u8>,
    pub post: Option<Post>,
    pub reflections: Option<Reflections>,
    pub planar: Option<bool>,
}
static LOOK: OnceLock<Look> = OnceLock::new();

pub fn get() -> Look {
    LOOK.get().copied().unwrap_or_default()
}

impl Look {
    pub fn bounce(self) -> Bounce {
        self.gi.unwrap_or(
            if self.lean
                && self.bounces.is_none()
                && self.levels.is_none()
                && self.planar != Some(true)
                && !matches!(self.reflections, Some(Reflections::On | Reflections::Only))
            {
                Bounce::Off
            } else {
                Bounce::On
            },
        )
    }
    pub fn passes(self) -> u8 {
        if self.bounce() == Bounce::Off {
            0
        } else {
            self.bounces.unwrap_or(if self.lean { 1 } else { 2 })
        }
    }
    pub fn levels(self) -> u8 {
        if self.bounce() == Bounce::Off {
            0
        } else {
            self.levels.unwrap_or(if self.lean { 1 } else { 3 })
        }
    }
    pub fn specular(self) -> Reflections {
        self.reflections.unwrap_or(
            if (self.lean && self.planar != Some(true)) || self.bounce() != Bounce::On {
                Reflections::Off
            } else {
                Reflections::On
            },
        )
    }
    pub fn finish(self) -> Post {
        if self.specular() == Reflections::Only {
            return Post::Off;
        }
        self.post
            .unwrap_or(if self.lean { Post::Off } else { Post::On })
    }
    pub(crate) fn parse(args: &[String]) -> Result<(Self, &[String])> {
        Self::default().apply(args)
    }
    fn apply(self, args: &[String]) -> Result<(Self, &[String])> {
        let mut look = self;
        let mut options = args;
        loop {
            match options {
                [flag, value, rest @ ..] if flag == "--trees" => {
                    crate::forest::trees::select(value)?;
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--boulder" => {
                    crate::cover::boulder::select(value)?;
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--cover" => {
                    crate::cover::select(value)?;
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--effects" => {
                    crate::particles::select(value)?;
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--wind" => {
                    look.wind = crate::wind::Weather::read(value)?;
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--light" => {
                    look.light = match value.as_str() {
                        "day" => 0,
                        "dusk" => 1,
                        "night" => 2,
                        _ => bail!("Expected day, dusk or night"),
                    };
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--post" => {
                    look.post = Some(match value.as_str() {
                        "on" => Post::On,
                        "off" => Post::Off,
                        "ao" => Post::Occlusion,
                        "bloom" => Post::Bloom,
                        "shafts" => Post::Shafts,
                        _ => bail!("Expected on, off, ao, bloom or shafts"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--gi-levels" => {
                    look.levels = Some(match value.as_str() {
                        "1" => 1,
                        "2" => 2,
                        "3" => 3,
                        _ => bail!("Expected 1, 2 or 3 diffuse lighting grids"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--bounces" => {
                    look.bounces = Some(match value.as_str() {
                        "1" => 1,
                        "2" => 2,
                        _ => bail!("Expected one or two diffuse bounces (1 or 2)"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--water" => {
                    look.planar = Some(match value.as_str() {
                        "planar" => true,
                        "field" => false,
                        _ => bail!("Expected planar or field"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--reflections" => {
                    look.reflections = Some(match value.as_str() {
                        "on" => Reflections::On,
                        "off" => Reflections::Off,
                        "only" => Reflections::Only,
                        _ => bail!("Expected on, off or only"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--gi" => {
                    look.gi = Some(match value.as_str() {
                        "on" => Bounce::On,
                        "off" => Bounce::Off,
                        "only" => Bounce::Only,
                        _ => bail!("Expected on, off or only"),
                    });
                    options = rest;
                }
                [flag, value, rest @ ..] if flag == "--quality" => {
                    look.lean = match value.as_str() {
                        "full" => false,
                        "lean" => true,
                        _ => bail!("Expected full or lean"),
                    };
                    options = rest;
                }
                [flag, rest @ ..] if flag == "--clean" => {
                    look.clean = true;
                    options = rest;
                }
                _ => break,
            }
        }
        if look.gi == Some(Bounce::Off) && (look.bounces.is_some() || look.levels.is_some()) {
            bail!("Remove --bounces and --gi-levels when --gi is off");
        }
        if look.specular() != Reflections::Off && look.bounce() != Bounce::On {
            bail!("Use --gi on for reflections");
        }
        if look.specular() == Reflections::Only && look.post.is_some_and(|p| p != Post::Off) {
            bail!("Omit --post or use --post off with --reflections only");
        }
        if look.planar == Some(true) && look.specular() == Reflections::Off {
            bail!("Enable reflections and diffuse light to request planar water");
        }
        Ok((look, options))
    }
    pub fn record(self) -> serde_json::Value {
        serde_json::json!({"trees":crate::forest::trees::get().summary(),"cover_shader":crate::capture::digest(crate::cover::KERNEL.as_bytes()),"boulder":crate::cover::boulder::summary(),"cover":crate::cover::get().summary(),"effects":crate::particles::get().summary(),"wind":self.wind,"light":(["day","dusk","night"][self.light as usize]),
            "water":match self.planar {Some(true)=>"planar",Some(false)=>"field",None=>"auto"},
            "quality":if self.lean{"lean"}else{"full"},"hud":!self.clean,"post":self.finish().name(),"reflections":self.specular().name(),"bounces":self.passes(),"gi_levels":self.levels(),"gi":(["off","on","only"][self.bounce() as usize])})
    }
    pub fn sun(self) -> V {
        match self.light {
            1 => V(-0.64, 0.18, -0.83),
            2 => V(0.49, 0.64, -0.74),
            _ => V(-0.69, 0.83, -0.48),
        }
        .unit()
    }
}

#[cfg(feature = "fir-creek")]
fn creek_retake_source(args: &[String]) -> Option<&String> {
    // Renderer and scene switches precede the verb. They must not reset the
    // saved wind, lighting or effect recipe when reproducing a capture.
    let [op, flags @ .., command, _, source, _] = args else {
        return None;
    };
    if op != "creek" || command != "retake" {
        return None;
    }
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--exact" => continue,
            "--scene" | "--backend" | "--validation" | "--dxc" | "--temporal" | "--draws"
            | "--particle-blend" => {
                flags.next()?;
            }
            _ => return None,
        }
    }
    Some(source)
}

pub fn configure(args: &[String]) -> Result<&[String]> {
    let preset = match args {
        [flag, dir, rest @ ..] if flag == "--look" => Some((dir, rest)),
        [op, cmd, dir, _] if op == "look" && cmd == "retake" => Some((dir, args)),
        #[cfg(feature = "fir-creek")]
        [op, ..] if op == "creek" => creek_retake_source(args).map(|dir| (dir, args)),
        _ => None,
    };
    let (settings, rest) = if let Some((dir, rest)) = preset {
        let pack = crate::look::Bundle::open(std::path::Path::new(dir))?;
        let result = pack.lighting.apply(rest)?;
        pack.install();
        result
    } else {
        let parsed = Look::parse(args)?;
        #[cfg(feature = "fir-creek")]
        if creek_retake_source(parsed.1).is_some() {
            bail!("Place --look DIR before overrides when retaking a forest capture");
        }
        if matches!(parsed.1,[op,cmd,..] if op=="look"&&cmd=="retake") {
            bail!("Place --look DIR before overrides when retaking a capture");
        }
        parsed
    };
    if rest.first().is_some_and(|arg| arg == "--look") {
        bail!("Place --look DIR once before other presentation options");
    }
    if LOOK.set(settings).is_err() {
        bail!("Presentation already configured")
    }
    Ok(rest)
}

pub use crate::mesh::Lamp;

pub fn extend(
    look: Look,
    globals: &mut Vec<u8>,
    static_lights: &[Lamp],
    moving: &Mesh,
    anchor: V,
    levels: u8,
) {
    let count = (static_lights.len() + moving.lights.len()).min(LAMPS);
    let mut vec4 = |v: V, w: f32| {
        for v in [v.0, v.1, v.2, w] {
            globals.extend(v.to_ne_bytes())
        }
    };
    vec4(
        V(f32::from(look.light), f32::from(look.lean), count as f32),
        moving.feet.len().min(FEET) as f32,
    );
    vec4(anchor, f32::from(levels));
    for l in moving.lights.iter().chain(static_lights).take(count) {
        vec4(l.at, l.radius);
        vec4(l.tint, l.intensity);
        vec4(V::default(), l.spread);
    }
    for _ in count..LAMPS {
        vec4(V::default(), 0.);
        vec4(V::default(), 0.);
        vec4(V::default(), 0.);
    }
    for &(p, r) in moving.feet.iter().take(FEET) {
        vec4(p, r);
    }
    globals.resize(BYTES as usize, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "fir-creek")]
    #[test]
    fn creek_retake_keeps_the_saved_look_across_renderer_options() {
        let source = |line: &str| {
            let args: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
            creek_retake_source(&args).cloned()
        };
        for flags in [
            "",
            "--scene other.json",
            "--temporal off",
            "--draws direct",
            "--particle-blend standard",
            "--exact",
            "--backend native --exact --temporal wind",
            "--exact --scene other.json --particle-blend split",
            "--particle-blend split --draws indirect --temporal wind",
            "--draws indirect --backend native --temporal wind",
            "--backend native --validation debug --scene other.json --temporal wind",
            "--dxc compiler.dll --backend dx12",
        ] {
            let cmd = format!("creek {flags} retake pack saved new");
            assert_eq!(source(&cmd).as_deref(), Some("saved"));
        }
        assert_eq!(source("creek --scene retake pack saved new"), None);
        assert_eq!(source("creek --exact --scene retake pack saved new"), None);
        assert_eq!(source("creek shot retake pack saved new"), None);
        assert_eq!(source("creek --backend native shot pack saved new"), None);
        assert_eq!(
            source("--wind gale creek --temporal off retake pack saved new"),
            None
        );
    }

    #[test]
    fn specular_uses_an_active_field() {
        use Reflections::*;
        let parse = |a: &[&str]| {
            Look::parse(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>()).map(|p| p.0)
        };
        assert_eq!(Look::default().specular(), On);
        assert_eq!(parse(&["--gi", "only"]).unwrap().specular(), Off);
        assert_eq!(parse(&["--gi", "off"]).unwrap().specular(), Off);
        assert_eq!(
            parse(&["--quality", "lean", "--gi", "on"])
                .unwrap()
                .specular(),
            Off
        );
        let opt = parse(&["--reflections", "only", "--quality", "lean"]).unwrap();
        assert_eq!(
            (opt.bounce(), opt.specular(), opt.finish(), opt.levels()),
            (Bounce::On, Only, Post::Off, 1)
        );
        assert_eq!(opt.record()["reflections"], "only");
        assert_eq!(On.next().next().next(), On);
        assert!(parse(&["--reflections", "on", "--gi", "only"]).is_err());
        assert!(parse(&["--gi", "off", "--reflections", "only"]).is_err());
        assert!(parse(&["--post", "ao", "--reflections", "only"]).is_err());
        assert!(parse(&["--reflections", "unknown"]).is_err());
    }
    #[test]
    fn planar_water_is_explicit_on_lean_and_requires_reflections() {
        let parse = |s: &str| {
            Look::parse(
                &s.split_ascii_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
            .map(|(o, _)| o)
        };
        assert!(parse("--water unknown").is_err());
        assert!(parse("--water planar --reflections off").is_err());
        assert!(parse("--water planar --gi off").is_err());
        let lean = parse("--quality lean --water planar").unwrap();
        assert_eq!(lean.specular(), Reflections::On);
        assert_eq!(lean.levels(), 1);
        assert_eq!(lean.record()["water"], "planar");
        assert_eq!(parse("--water field").unwrap().planar, Some(false));
        assert_eq!(Look::default().planar, None);
    }
    #[test]
    fn bounded_light_table_and_settings() {
        let mut mesh = Mesh::default();
        for i in 0..100 {
            mesh.light(V::default(), 1., 0xfff0aa, i as f32);
            mesh.feet.push((V::default(), 1.));
        }
        mesh.lights[0].spread = 0.22;
        let mut data = vec![0; 128];
        extend(Look::default(), &mut data, &[], &mesh, V(1.25, 0., -2.5), 3);
        assert_eq!(data.len() as u64, BYTES);
        assert_eq!(f32::from_ne_bytes(data[204..208].try_into().unwrap()), 0.22);
        assert_eq!(
            f32::from_ne_bytes(data[136..140].try_into().unwrap()),
            LAMPS as f32
        );
        assert_eq!(
            f32::from_ne_bytes(data[140..144].try_into().unwrap()),
            FEET as f32
        );
        let args = [
            "--clean",
            "--light",
            "night",
            "--quality",
            "lean",
            "hunt",
            "demo",
        ]
        .map(str::to_owned);
        let (look, rest) = Look::parse(&args).unwrap();
        assert!(look.clean && look.lean && look.light == 2);
        assert_eq!(rest, ["hunt", "demo"]);
        assert_eq!(look.bounce(), Bounce::Off);
        assert_eq!(look.finish(), Post::Off);
        assert_eq!(Look::default().finish(), Post::On);
        assert_eq!(Post::On.next().next().next().next().next(), Post::On);
        for variant in [
            Post::On,
            Post::Off,
            Post::Occlusion,
            Post::Bloom,
            Post::Shafts,
        ] {
            let args = [
                "--post".into(),
                variant.name().into(),
                "--quality".into(),
                "lean".into(),
            ];
            assert_eq!(Look::parse(&args).unwrap().0.finish(), variant);
        }
        assert!(Look::parse(&["--post".into(), "unknown".into()]).is_err());
        assert_eq!(Look::default().bounce(), Bounce::On);
        assert_eq!(Look::default().passes(), 2);
        assert_eq!(look.passes(), 0);
        assert_eq!(look.levels(), 0);
        assert_eq!(Look::default().levels(), 3);
        assert_eq!(
            data[144..160],
            [1.25f32, 0., -2.5, 3.].map(f32::to_ne_bytes).as_flattened()[..]
        );
        for n in 1u8..=3 {
            let opts = [
                "--quality".into(),
                "lean".into(),
                "--gi-levels".into(),
                n.to_string(),
            ];
            let custom = Look::parse(&opts).unwrap().0;
            assert_eq!(custom.levels(), n);
            assert_eq!(custom.bounce(), Bounce::On);
            assert_eq!(custom.record()["gi_levels"], n);
        }
        for n in ["0", "4", "-1", "01"] {
            assert!(Look::parse(&["--gi-levels".into(), n.into()]).is_err());
        }
        assert!(
            Look::parse(&[
                "--gi-levels".into(),
                "2".into(),
                "--gi".into(),
                "off".into()
            ])
            .is_err()
        );
        for (args, count) in [
            (vec!["--bounces", "1"], 1),
            (vec!["--bounces", "2", "--quality", "lean"], 2),
            (vec!["--quality", "lean", "--gi", "only"], 1),
            (vec!["--gi", "off"], 0),
        ] {
            let opts = args.into_iter().map(String::from).collect::<Vec<_>>();
            assert_eq!(Look::parse(&opts).unwrap().0.passes(), count);
        }
        assert!(Look::parse(&["--bounces".into(), "3".into()]).is_err());
        assert!(
            Look::parse(&["--bounces".into(), "2".into(), "--gi".into(), "off".into()]).is_err()
        );
        assert_eq!(Bounce::On.next().next().next(), Bounce::On);
        let (debug, _) = Look::parse(&["--gi".into(), "only".into()]).unwrap();
        assert_eq!(debug.bounce(), Bounce::Only);
        assert!(Look::parse(&["--gi".into(), "bad".into()]).is_err());
        assert!(Look::parse(&["--light".into(), "bad".into()]).is_err());
    }
}

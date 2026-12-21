use crate::{math::V, mesh::Mesh};
use anyhow::{Result, bail};
use std::sync::OnceLock;

const LAMPS: usize = 24;
const FEET: usize = 12;
pub const BYTES: u64 = (8 + 1 + 2 * LAMPS as u64 + FEET as u64) * 16;

#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub light: u8,
    pub clean: bool,
    pub lean: bool,
}
static LOOK: OnceLock<Look> = OnceLock::new();

pub fn get() -> Look {
    LOOK.get().copied().unwrap_or_default()
}

impl Look {
    fn parse(args: &[String]) -> Result<(Self, &[String])> {
        let mut look = Self::default();
        let mut options = args;
        loop {
            match options {
                [flag, value, rest @ ..] if flag == "--light" => {
                    look.light = match value.as_str() {
                        "day" => 0,
                        "dusk" => 1,
                        "night" => 2,
                        _ => bail!("Expected day, dusk or night"),
                    };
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
        Ok((look, options))
    }
    pub fn record(self) -> serde_json::Value {
        serde_json::json!({"light":(["day","dusk","night"][self.light as usize]),
            "quality":if self.lean{"lean"}else{"full"},"hud":!self.clean})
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

pub fn configure(args: &[String]) -> Result<&[String]> {
    let (settings, rest) = Look::parse(args)?;
    if LOOK.set(settings).is_err() {
        bail!("Presentation already configured")
    }
    Ok(rest)
}

#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub at: V,
    pub radius: f32,
    pub tint: V,
    pub intensity: f32,
}
pub fn extend(globals: &mut Vec<u8>, static_lights: &[Lamp], moving: &Mesh) {
    let look = get();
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
    for l in moving.lights.iter().chain(static_lights).take(count) {
        vec4(l.at, l.radius);
        vec4(l.tint, l.intensity);
    }
    for _ in count..LAMPS {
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
    #[test]
    fn bounded_light_table_and_settings() {
        let mut mesh = Mesh::default();
        for i in 0..100 {
            mesh.light(V::default(), 1., 0xfff0aa, i as f32);
            mesh.feet.push((V::default(), 1.));
        }
        let mut data = vec![0; 128];
        extend(&mut data, &[], &mesh);
        assert_eq!(data.len() as u64, BYTES);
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
        assert!(Look::parse(&["--light".into(), "bad".into()]).is_err());
    }
}

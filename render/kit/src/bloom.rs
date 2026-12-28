use taktvale_frame::{Graph, Image, PassId, TextureInfo};
use taktvale_gpu::*;

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub pass: PassId,
    pub from: Image,
    pub texel: [f32; 2],
}

pub struct Bloom {
    pub down: Vec<Step>,
    pub up: Vec<Step>,
    pub result: Image,
}

const ADD: BlendOp = BlendOp::Add {
    src: Factor::One,
    dst: Factor::One,
};
const HOLD: BlendOp = BlendOp::Add {
    src: Factor::Zero,
    dst: Factor::One,
};
pub const BLEND: Blend = Blend {
    color: ADD,
    alpha: HOLD,
};

pub fn declare(
    g: &mut Graph,
    section: &str,
    source: Image,
    size: [u32; 2],
    levels: u32,
    format: Format,
) -> Bloom {
    let (mut down, mut up, mut images) = (vec![], vec![], vec![]);
    let texel = |size: [u32; 2]| size.map(|s| 1. / s as f32);
    let (mut from, mut last) = (source, size);
    for i in 1..=levels {
        let half = size.map(|s| (s >> i).max(2));
        let pass = g.raster(section, &format!("bloom down {i}"));
        g.sample(pass, from, Stages::FRAGMENT);
        down.push(Step {
            pass,
            from,
            texel: texel(last),
        });
        let image = g.transient(&format!("bloom {i}"), TextureInfo::new(format, half));
        from = g.color(pass, image, Load::Undefined);
        images.push((from, half));
        last = half
    }
    for i in (1..images.len()).rev() {
        let (small, size) = images[i];
        let pass = g.raster(section, &format!("bloom up {i}"));
        g.sample(pass, small, Stages::FRAGMENT);
        up.push(Step {
            pass,
            from: small,
            texel: texel(size),
        });
        images[i - 1].0 = g.color(pass, images[i - 1].0, Load::Keep)
    }
    Bloom {
        down,
        up,
        result: images[0].0,
    }
}

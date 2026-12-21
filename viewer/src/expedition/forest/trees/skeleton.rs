use super::*;
use crate::math::Z;
use std::f32::consts::TAU;

pub(crate) const STRIDE: usize = 32;
pub(crate) const SLOTS: usize = 512;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shoot {
    pub start: V,
    pub end: V,
    pub width: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Limb {
    pub address: [u8; 2],
    pub seed: u32,
    pub root: V,
    pub elbow: V,
    pub tip: V,
    pub ray: V,
    pub t: f32,
    pub radius: f32,
    pub gain: f32,
    pub shoots: Vec<Shoot>,
}
impl Limb {
    fn record(&self) -> Value {
        let forks = self
            .shoots
            .iter()
            .map(|s| json!({"from":s.start.array(),"to":s.end.array(),"width":s.width}))
            .collect::<Vec<_>>();
        json!({"address":self.address,"root":self.root.array(),"elbow":self.elbow.array(),"tip":self.tip.array(),
            "radius":self.radius,"wind_gain":self.gain,"shoots":forks})
    }
    fn packed(&self) -> [u8; STRIDE] {
        let span = self.tip - self.root;
        let axis = span.unit();
        let values = [
            self.root.0,
            self.root.1,
            self.root.2,
            1. / span.length().max(1e-6),
            axis.0,
            axis.1,
            axis.2,
            self.gain,
        ];
        let mut bytes = [0u8; STRIDE];
        bytes.copy_from_slice(values.map(f32::to_ne_bytes).as_flattened());
        bytes
    }
}
pub(crate) struct Crown {
    pub limbs: Vec<Limb>,
    stem: [(V, f32); 6],
    height_scale: f32,
}
impl Crown {
    pub(in crate::forest) fn new(s: &Species, form: Form, variant: usize) -> Self {
        let fir = form == Form::Fir;
        let mut limbs = vec![];
        for level in 0..s.levels {
            let t = f32::from(level) / f32::from(s.levels - 1);
            let start = s.first_branch;
            let stop = if fir { 0.947 } else { 0.949 - s.lift };
            for spoke in 0..s.spokes {
                let address = [level, spoke];
                if s.pruned.binary_search(&address).is_ok() {
                    continue;
                }
                let seed = s.seed
                    ^ u32::from(level).wrapping_mul(0x94d049bb)
                    ^ u32::from(spoke).wrapping_mul(0x71c728bd)
                    ^ (variant as u32).wrapping_mul(0xa0761d65);
                let mut rng = Noise::seed(seed.rotate_left(13) ^ seed);
                let whorl = f32::from(spoke) / f32::from(s.spokes);
                let angle = whorl * TAU
                    + f32::from(level) * s.twist_deg.to_radians()
                    + rng.between(-0.26, 0.26);
                let ray = Z.offset(angle);
                let side = ray.cross(Y);
                let at = start + (stop - start) * t + rng.between(-0.015, 0.015);
                let root = s.spine(at);
                let shape = if fir {
                    1. - 0.83 * t.powf(1.35)
                } else {
                    1. - 0.79 * t * t
                };
                let reach = s.spread * shape * rng.between(0.75, 1.08) * (0.63 + 0.37 * s.growth);
                let lift = if fir {
                    s.lift * (1. - t) + 0.021 * t
                } else {
                    s.lift * (0.74 + 0.26 * t)
                };
                let tip = s.spine(at + lift) + ray * reach + Y * rng.between(-0.012, 0.015);
                let elbow = root.blend(tip, 0.54)
                    + side * rng.between(-0.084, 0.084) * reach
                    + if fir {
                        -Y * reach * 0.12
                    } else {
                        ray * 0.031 - Y * 0.019
                    };
                let radius = s.leaf_scale
                    * (0.61 + 0.39 * s.growth)
                    * if fir {
                        reach * 0.36
                    } else {
                        rng.between(0.094, 0.142) * (1. - 0.19 * t)
                    };
                let gain = rng.between(0.75, 1.17) * (0.74 + 0.34 * t) * (1.27 - 0.27 * s.growth);
                let mut shoots = vec![];
                for j in 0..s.forks {
                    let u = (f32::from(j) + 0.5) / f32::from(s.forks);
                    let at = if u < 0.5 {
                        root.blend(elbow, 0.45 + u)
                    } else {
                        elbow.blend(tip, u - 0.36)
                    };
                    if fir {
                        for sign in [-1., 1.] {
                            let lateral = side * sign * radius * (1.13 - 0.58 * u);
                            let end = at
                                + lateral
                                + ray * reach * rng.between(0.19, 0.34)
                                + Y * reach * rng.between(-0.23, 0.06);
                            shoots.push(Shoot {
                                start: at,
                                end,
                                width: radius * (0.31 - 0.12 * u),
                            });
                        }
                    } else {
                        let sign = if j % 2 == 0 { 1. } else { -1. };
                        let end = at
                            + side * (sign * radius * rng.between(0.67, 1.08))
                            + ray * (reach * 0.28)
                            + Y * radius * rng.between(0.24, 0.78);
                        shoots.push(Shoot {
                            start: at,
                            end,
                            width: radius * rng.between(0.49, 0.83),
                        });
                    }
                }
                limbs.push(Limb {
                    address,
                    seed,
                    root,
                    elbow,
                    tip,
                    ray,
                    t,
                    radius,
                    gain,
                    shoots,
                });
            }
        }
        Self {
            limbs,
            stem: s.stem(),
            height_scale: s.scale(),
        }
    }
    pub fn append(&self, joints: &mut Vec<[u8; STRIDE]>) -> usize {
        let start = joints.len();
        joints.extend(self.limbs.iter().map(Limb::packed));
        start
    }
    pub fn inspect(&self, name: &str, variant: usize) -> Value {
        let boughs = self.limbs.iter().map(Limb::record).collect::<Vec<_>>();
        let stem = self
            .stem
            .iter()
            .map(|(p, r)| json!({"centre":p.array(),"radius":r}))
            .collect::<Vec<_>>();
        json!({"species":name,"variant":variant,"height_scale":self.height_scale,"trunk":stem,"branches":boughs})
    }
}

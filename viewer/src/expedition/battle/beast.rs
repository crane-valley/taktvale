use super::{aim, units};
use crate::{math::*, mesh::*};
use std::f32::consts::TAU;
use taktvale_action::hunt::{Hunt, Pattern};

const INK: u32 = 0x192b3f;
const SHELL: u32 = 0x176062;
const TEAL: u32 = 0x2f8880;
const BRASS: u32 = 0xf0af51;
const IVORY: u32 = 0xffdd98;
const WOOD_RED: u32 = 0xad4731;
const LIT: u32 = 0x7effcf;

struct Beast {
    centre: V,
    head: V,
    right: V,
    forward: V,
    walk: f32,
    t: f32,
    warning: bool,
    defeated: bool,
    flash: bool,
}
impl Beast {
    fn colour(&self) -> u32 {
        if self.defeated {
            0x436572
        } else if self.warning {
            0xff6b27
        } else {
            LIT
        }
    }

    fn legs(&self, m: &mut Mesh) {
        let r = self.right;
        let f = self.forward;
        for side in [-1., 1.] {
            for i in -1..=1 {
                let phase = self.walk + i as f32 * 2.16 + side * 1.55;
                let step = if self.walk == 0. { 0. } else { phase.sin() };
                let outward = (r * side + f * i as f32 * 0.65).unit();
                let shoulder = self.centre + outward * 1.17 - Y * 0.31 + f * i as f32 * 0.36;
                let knee = shoulder + outward * 1.09 + Y * (0.59 + step * 0.16) + f * step * 0.28;
                let point = knee + outward * 0.41 + f * (step * 0.19);
                let toe = V(point.0, 0.22 + step.max(0.) * 0.52, point.2);
                m.rod(shoulder, knee, 0.25, INK, STONE);
                m.rod(shoulder, shoulder.blend(knee, 0.4), 0.368, BRASS, GOLD);
                m.taper(
                    shoulder.blend(knee, 0.39),
                    knee,
                    [0.34, 0.46],
                    7,
                    TEAL,
                    STONE,
                );
                m.stone(knee, V(0.44, 0.38, 0.46), 7, INK, GOLD);
                let pin = knee + outward * 0.41;
                m.rod(knee, pin, 0.236, BRASS, GOLD);
                m.rod(pin, pin + outward * 0.018, 0.133, self.colour(), GLOW);
                m.taper(knee, toe, [0.25, 0.156], 7, INK, GOLD);
                m.taper(
                    knee.blend(toe, 0.21),
                    knee.blend(toe, 0.68),
                    [0.37, 0.235],
                    7,
                    SHELL,
                    GOLD,
                );
                m.rod(
                    knee.blend(toe, 0.62),
                    knee.blend(toe, 0.71),
                    0.246,
                    BRASS,
                    GOLD,
                );
                m.feet.push((V(toe.0, 0., toe.2), 0.58));
                m.stone(toe, V(0.36, 0.254, 0.364), 7, 0x383848, STONE);
                for v in [-0.14, 0.14] {
                    let along = Y.cross(outward);
                    m.taper(
                        toe + along * v,
                        toe + outward * 0.48 + along * v * 1.35 - Y * 0.182,
                        [0.111, 0.006],
                        5,
                        IVORY,
                        GOLD,
                    );
                }
            }
        }
    }
    fn carapace(&self, m: &mut Mesh) {
        let t = self.t;
        let p = self.centre;
        m.stone(
            p,
            V(1.88, 1.38, 1.88),
            16,
            if self.flash { 0xffbb6e } else { INK },
            GOLD,
        );
        let up = Y;
        for i in 0..12 {
            let a = TAU * i as f32 / 12.;
            let d = self.forward * a.cos() + self.right * a.sin();
            let tan = Y.cross(d);
            let ridge = p + d * 1.93 + up * 0.1;
            let top = p + d * 0.82 + up * 1.58;
            let bottom = p + d * 1.78 - up * 0.54;
            let c = if self.flash {
                0xffcf87
            } else if i % 2 == 0 {
                TEAL
            } else {
                SHELL
            };
            for s in [-1., 1.] {
                let outer = ridge + tan * s * 0.51 - d * 0.084;
                let high = top + tan * s * 0.237 - d * 0.04;
                m.quad([top, high, outer, ridge + d * 0.17], d + Y, c, GOLD);
                m.tri([ridge + d * 0.17, outer, bottom], d, c, GOLD);
                m.rod(bottom, outer, 0.046, BRASS, GOLD);
                m.rod(outer, high, 0.022, 0x143643, GOLD);
            }
            m.rod(ridge + d * 0.19, top, 0.049, BRASS, GOLD);
            let eye = ridge + d * 0.105 + Y * 0.2;
            m.stone(eye, V(0.09, 0.136, 0.09), 6, self.colour(), GLOW);
        }
        let seat = p + Y * 1.29;
        m.taper(seat, seat + Y * 0.41, [1.22, 1.01], 12, 0x24434d, GOLD);
        m.rod(seat + Y * 0.31, seat + Y * 0.45, 1.05, BRASS, GOLD);
        let b = p + Y * 1.73 - self.forward * 0.23;
        let top = b + Y * 1.38;
        m.taper(b, top, [0.79, 0.45], 12, WOOD_RED, GOLD);
        m.rod(b, b + Y * 0.15, 0.87, BRASS, GOLD);
        m.rod(top - Y * 0.1, top, 0.53, BRASS, GOLD);
        for i in 0..8 {
            let d = X.offset(TAU * i as f32 / 8. + t * 0.35);
            m.rod(b + d * 0.775, top + d * 0.43, 0.049, IVORY, GOLD);
            m.rod(
                b + d * 0.77 + Y * 0.23,
                top + d * 0.41 - Y * 0.33,
                0.041,
                self.colour(),
                GLOW,
            );
        }
        m.taper(top - Y * 0.02, top + Y * 0.27, [0.68, 0.12], 8, SHELL, GOLD);
        m.stone(top + Y * 0.29, V(0.14, 0.2, 0.14), 6, BRASS, GOLD);
        for s in [-1., 1.] {
            let pole = b + self.right * (s * 0.68);
            let tip = pole + self.right * s * 1.33 + Y * 1.98 - self.forward * 0.36;
            m.rod(pole, tip, 0.065, BRASS, GOLD);
            let mid = pole.blend(tip, 0.68);
            let end = tip - self.forward * 1.56 + Y * (0.07 * (s + t * 3.).sin());
            m.tri([mid, tip, end], self.right * s + Y * 0.21, WOOD_RED, CLOTH);
            m.rod(tip, end, 0.026, IVORY, GOLD);
            m.stone(tip, V(0.091, 0.145, 0.091), 7, IVORY, GLOW);
        }
        for j in 0..5 {
            let t = j as f32 / 5.;
            let q = p - self.forward * (1.45 + t * 2.2)
                + Y * (0.34 + t * t * 0.45)
                + self.right * (self.t * 2. + t * 1.6).sin() * t * 0.61;
            m.stone(
                q,
                V(0.5 - t * 0.23, 0.41, 0.52),
                7,
                if j % 2 == 0 { BRASS } else { SHELL },
                GOLD,
            );
            m.taper(
                q,
                q + Y * 0.91 - self.forward * 0.24,
                [0.21, 0.],
                5,
                IVORY,
                GOLD,
            );
        }
    }

    fn face(&self, m: &mut Mesh) {
        let r = self.right;
        let f = self.forward;
        let h = self.head;
        m.taper(self.centre, h, [1.2, 0.76], 10, 0x393f49, STONE);
        m.stone(
            h,
            V(1.08, 1., 1.01),
            12,
            if self.flash { 0xe98b49 } else { 0x1a4245 },
            GOLD,
        );
        let visor = h + f * 0.72;
        let brow = visor + Y * 0.41;
        m.stone(visor, V(0.77, 0.53, 0.57), 10, INK, STONE);
        m.stone(
            visor - Y * 0.32 + f * 0.17,
            V(0.61, 0.27, 0.51),
            8,
            WOOD_RED,
            GOLD,
        );
        for side in [-1., 1.] {
            let x = r * side;
            let jaw = visor + x * 0.61 - Y * 0.19;
            m.taper(
                jaw,
                jaw + f * 0.61 - Y * 0.46,
                [0.157, 0.09],
                6,
                IVORY,
                GOLD,
            );
            m.taper(
                jaw + f * 0.61 - Y * 0.46,
                jaw + f * 0.94 - Y * 0.1,
                [0.09, 0.],
                6,
                IVORY,
                GOLD,
            );
            let cheek = h + f * 0.61 + x * 0.66;
            m.stone(cheek, V(0.44, 0.6, 0.41), 8, TEAL, GOLD);
            let a = visor + x * 0.19 + Y * 0.12 + f * 0.571;
            let b = visor + x * 0.67 + Y * 0.32 + f * 0.325;
            m.taper(a, b, [0.072, 0.113], 6, self.colour(), GLOW);
            m.rod(a + Y * 0.135, b + Y * 0.177, 0.095, BRASS, GOLD);
            let root = h + x * 0.76 + Y * 0.57;
            let bend = root + x * 0.59 + Y * 0.39 - f * 0.17;
            let apex = bend + x * 0.54 + Y * 0.665 - f * 0.31;
            m.rod(root - x * 0.09, bend, 0.23, BRASS, GOLD);
            m.taper(bend, apex, [0.203, 0.126], 7, IVORY, GOLD);
            m.taper(
                apex,
                apex - x * 0.1 + Y * 0.85 + f * 0.47,
                [0.133, 0.],
                6,
                IVORY,
                GOLD,
            );
            m.taper(
                bend,
                bend - x * 0.045 + Y * 1. + f * 0.39,
                [0.165, 0.],
                6,
                0xf5dfaa,
                GOLD,
            );
            m.taper(
                apex,
                apex + x * 0.61 + Y * 0.32 + f * 0.17,
                [0.11, 0.],
                6,
                BRASS,
                GOLD,
            );
            let ear = h + x * 0.94;
            m.taper(
                ear,
                ear + x * 0.6 + Y * 0.15 - f * 0.56,
                [0.24, 0.02],
                6,
                WOOD_RED,
                CLOTH,
            );
            m.rod(ear, ear - Y * 0.45, 0.029, BRASS, GOLD);
            m.stone(ear - Y * 0.56, V(0.14, 0.19, 0.14), 8, BRASS, GOLD);
        }
        let medallion = brow + Y * 0.14 + f * 0.37;
        m.rod(brow - f * 0.18, medallion, 0.389, BRASS, GOLD);
        m.rod(medallion, medallion + f * 0.051, 0.305, INK, GOLD);
        let gem = medallion + f * 0.083;
        for s in [-1., 1.] {
            m.taper(
                gem,
                gem + Y * s * 0.273,
                [0.161, 0.],
                4,
                self.colour(),
                GLOW,
            );
        }
    }
}

pub fn draw(m: &mut Mesh, hunt: &Hunt, tick: u32, flash: bool) {
    let boss = hunt.state().boss;
    let t = tick as f32 / 60.;
    let down = if boss.hp == 0 { 1. } else { 0. };
    let warning = boss
        .cast
        .is_some_and(|c| tick < c.start + u32::from(hunt.pattern(c.index).windup));
    let zones = hunt.zones(boss, tick);
    let walk = if boss.cast.is_none() && boss.hp > 0 {
        t * 4.5
    } else {
        0.
    };
    let forward = aim(boss.aim);
    let beast = Beast {
        centre: units(zones.shell.at) + Y * (0.065 * (t * 2.9).sin() - down * 0.91),
        head: units(zones.crown.at) - Y * (down * 1.15),
        right: forward.cross(Y),
        forward,
        t,
        walk,
        warning,
        flash,
        defeated: boss.hp == 0,
    };
    m.feet.push((units(boss.at), 2.84));
    if !beast.defeated {
        m.light(
            beast.head + forward * 0.66,
            3.1,
            beast.colour(),
            if warning { 1.4 } else { 0.55 },
        );
    }
    beast.legs(m);
    beast.carapace(m);
    beast.face(m);
    if let Some(c) = boss.cast
        && hunt.pattern(c.index).kind == Pattern::Crash
        && warning
    {
        m.halo(
            beast.centre + Y * 3.82,
            X,
            Z,
            1. + (t * 4.).sin() * 0.15,
            0xff922b,
            GLOW,
        );
    }
}

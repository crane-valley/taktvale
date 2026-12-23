use super::{motion::Courier, *};
use crate::rig::Draw;

pub(super) fn dyes(slot: usize, coat: u32) -> [u32; 3] {
    let trim = [0x62e9d7, 0xffb55d, 0xb3f774, 0xff94ba][slot];
    let hair = [0x352638, 0x273755, 0x76382b, 0x39225b][slot];
    [coat, trim, hair]
}

impl Courier<'_> {
    pub(super) fn outfit(
        &self,
        m: &mut Mesh,
        pose: &Walker,
        hips: V,
        body: [V; 3],
        shades: [u32; 3],
    ) {
        let slot = self.slot;
        let [across, up, back] = body;
        let right = X.offset(pose.yaw);
        let front = (-Z).offset(pose.yaw);
        let work = self.task.low;
        let speed = self.step.speed * (1. - 0.8 * work);
        let time = pose.time;
        let phase = self.step.cycle();
        let settle = (phase * 2. - 1.14).sin() * speed;
        let lag = (phase - 0.83).sin() * speed;
        let flutter = (time * 6. + slot as f32).sin();
        let glance = (time * 2.3 + 1.548 * slot as f32).sin();
        let turn = self.step.turn;
        let cape = hips + up * 0.434 + back * 0.139;
        let hem = back * (0.072 + speed * 0.225 + 0.022 * flutter)
            + right * (lag * 0.157 + turn * 0.23)
            + Y * (work * 0.152 + 0.163 * speed + 0.046 * settle);
        m.draws
            .push(Draw::new("mantle", cape, body, shades).flex(hem));
        let sling = cape - up * (0.394 + 0.027 * settle) + back * 0.313;
        let axis = (up + right * (turn * 0.17 + lag * 0.032)).unit();
        let pack = [axis.cross(back).unit(), axis, back];
        m.draws.push(Draw::new("satchel", sling, pack, shades));
        let hook = sling + across * 0.242 + axis * 0.086;
        let cord = (Y
            + front * (0.17 * speed - 0.31 * lag)
            + right * (0.028 * flutter + turn * 0.46 - 0.19))
            .unit();
        let side = cord.cross(-front).unit();
        m.draws.push(Draw::new(
            "lampion",
            hook,
            [side, cord, side.cross(cord)],
            shades,
        ));

        let head = hips + up * 0.679 + front * 0.034;
        let gaze = turn * 0.473 + glance * 0.153 * (1. - work);
        let nod = (Y
            + front
                * (0.012 + 0.365 * work + 0.046 * settle + 0.025 * glance
                    - 0.11 * self.task.rebound)
            + right * (0.13 * turn - 0.046 * lag + 0.036 * glance))
            .unit();
        let r = nod.cross(-front.offset(gaze)).unit();
        let b = r.cross(nod);
        let face = [r, nod, b];
        let hair = right * (0.043 * lag + 0.072 * turn) + back * (0.037 * speed);
        m.draws
            .push(Draw::new("wayfarer", head, face, shades).flex(hair));
        let brim = head + nod * (0.007 + 0.009 * settle);
        let visor = [1., 0.935, 1.027, 0.955][slot];
        m.draws.push(Draw::new(
            "sunshade",
            brim,
            [r * visor, nod, b * visor],
            shades,
        ));
        let tick = self.trip.at();
        let blink = ((tick + slot as u32 * 61) % (143 + slot as u32 * 14)).abs_diff(84) as f32;
        let smile = ease((self.task.warm - 0.72) / 0.28)
            * ease(((time * 3.2 + slot as f32).cos() + 0.5) / 0.46);
        let open = (0.105 + 0.895 * ease(blink / 5.))
            * (1. - 0.13 * work)
            * (1. - 0.86 * ease(smile * 2.));
        for sign in [-1., 1.] {
            let side = r * sign;
            let eye = head + side * 0.093 - b * 0.231 - nod * (0.008 + work * 0.009);
            let normal = (-b + side * 0.401).unit();
            let tangent = (side + b * 0.401).unit();
            if smile > 0.5 {
                let arch = 0.27 + 0.73 * ease(smile * 2. - 1.);
                m.draws.push(Draw::new(
                    "sun_arc",
                    eye,
                    [tangent, nod * arch, -normal],
                    shades,
                ));
            } else {
                m.draws.push(Draw::new(
                    "firefly",
                    eye,
                    [tangent, nod * open, -normal],
                    shades,
                ));
            }
            let ear = brim + side * (0.126 * visor) + nod * 0.251 + b * 0.011;
            let flex = side * (0.056 * settle + 0.012 * flutter)
                + b * (0.112 * speed + 0.037 * lag)
                - nod * (0.043 * speed + 0.026 * settle);
            let flick = (time * 4.1 + sign * 0.8 + slot as f32).sin();
            let tilt =
                (if slot == 1 { 0.275 } else { 0.073 }) * sign + 0.06 * flick + 0.041 * settle;
            let (sn, cs) = tilt.sin_cos();
            let shape = ["vixen", "leveret", "hart", "moth"][slot];
            m.draws.push(
                Draw::new(
                    shape,
                    ear,
                    [side * cs - nod * sn, nod * cs + side * sn, b],
                    shades,
                )
                .flex(flex),
            );
            let p = brim + side * 0.399 * visor + nod * 0.153 - b * 0.091;
            let line = (Y
                + front * (0.29 * speed + 0.19 * lag * sign)
                + right * (0.12 * flick + turn * 0.31))
                .unit();
            let x = line.cross(b).unit();
            m.draws.push(
                Draw::new("chime", p, [x, line, x.cross(line)], shades)
                    .flex(right * (0.026 * flutter) + back * 0.036 * speed),
            );
        }
    }
}

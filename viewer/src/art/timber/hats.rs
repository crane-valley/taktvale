use super::*;

pub(super) fn design(d: &mut Draft, at: V) {
    let axes = [X, Y, Z];
    // Lay out all four variants in the editable scene. Only one is drawn per seat.
    ranger(d.start("ranger", at, axes));
    cap(d.start("cap", at + X * 0.56, axes));
    straw(d.start("straw", at + X * 1.12, axes));
    hood(d.start("hood", at + X * 1.68, axes));
}

fn feather(m: &mut Form, base: V, end: V, width: f32, c: Paint) {
    let axis = (end - base).unit();
    let edge = Z.cross(axis).unit();
    let path = |t: f32| {
        curve(
            base,
            base.blend(end, 0.54) + V(-0.014, 0.022, 0.028),
            end,
            t,
        )
    };
    m.rings(
        8,
        10,
        |i, a| {
            let t = i as f32 / 9.;
            let r = width * (0.03 + (PI * t).sin().max(0.).powf(0.8));
            path(t) + edge * (a.cos() * r) + Z * (0.24 * r * a.sin())
        },
        c,
        true,
    );
    thread(
        m,
        9,
        |u| path(u) + Z * (width * 0.247 * (PI * u).sin()),
        0.0024,
        CREAM,
    );
    for t in [0.3, 0.52, 0.69] {
        let p = path(t) + Z * 0.006;
        m.line(p, p + (axis + edge) * (width * 0.74), 0.0019, CREAM);
    }
}

fn brim(m: &mut Form, colour: Paint, radius: f32) {
    let rim = |theta: f32, r: f32, y: f32| {
        let (sn, cs) = theta.sin_cos();
        let bend = 0.019 * cs * cs - 0.011 * sn + 0.006 * (3. * theta).sin();
        V(
            cs * radius * r,
            y + bend * r * r,
            sn * radius * r * 0.865 - 0.012,
        )
    };
    let levels = [
        (0.36, 0.084),
        (0.63, 0.078),
        (0.88, 0.073),
        (0.999, 0.078),
        (0.98, 0.089),
        (0.79, 0.094),
        (0.46, 0.101),
    ];
    m.rings(
        28,
        levels.len(),
        |j, a| rim(a, levels[j].0, levels[j].1),
        colour,
        true,
    );
    thread(m, 28, |t| rim(t * TAU, 0.993, 0.084), 0.006, wool(0x583235));
    thread(m, 28, |t| rim(t * TAU, 0.94, 0.092), 0.0028, OAT);
}

fn ranger(m: &mut Form) {
    brim(m, wool(0xbb6238), 0.215);
    m.rings(
        24,
        6,
        |i, a| {
            let (y, r) = [
                (0.082, 0.142),
                (0.104, 0.141),
                (0.14, 0.13),
                (0.18, 0.112),
                (0.194, 0.089),
                (0.18, 0.047),
            ][i];
            let tilt = (y - 0.08) * 0.16;
            V(
                a.cos() * r - tilt,
                y + 0.009 * (a * 2.).sin(),
                a.sin() * r * 0.92 - 0.019,
            )
        },
        wool(0xc3743d),
        true,
    );
    let band = |a: f32, h: f32| {
        V(
            0.142 * a.cos() - 0.005,
            0.112 + 0.006 * a.cos() + h,
            0.131 * a.sin() - 0.018,
        )
    };
    thread(m, 25, |t| band(t * TAU, 0.), 0.018, BOOT);
    thread(m, 25, |t| band(t * TAU, 0.011) + Z * 0.008, 0.004, RUSSET);
    let pin = band(2.33, 0.) + V(-0.014, 0., 0.018);
    feather(
        m,
        pin,
        pin + V(-0.099, 0.135, -0.051),
        0.024,
        wool(0x3ba899),
    );
    feather(m, pin, pin + V(-0.112, 0.068, 0.007), 0.017, wool(0xf4953a));
    m.ball(pin, V(0.027, 0.026, 0.022), 12, BRASS);
    bead(m, pin + Z * 0.018, 0.019, PINE);
    m.jewel(pin + Z * 0.031, X * 0.01, Y * 0.015, Z * 0.005, EDGE);
}

fn cap(m: &mut Form) {
    m.lathe(
        -Z * 0.012,
        &[
            (0.074, 0.137, 0.132),
            (0.118, 0.157, 0.141),
            (0.144, 0.151, 0.145),
            (0.174, 0.117, 0.121),
            (0.189, 0.034, 0.036),
        ],
        20,
        COAT,
    );
    m.ball(V(0., 0.081, 0.093), V(0.146, 0.017, 0.092), 16, INK);
    piping(m, V(0., 0.091, -0.009), 0.137, 0.132, 0.009, INK);
    piping(m, V(0., 0.102, -0.009), 0.14, 0.133, 0.004, BRASS);
    for i in 0..6 {
        let t = i as f32 * TAU / 6.;
        let dir = V(t.cos(), 0., t.sin());
        thread(
            m,
            6,
            |t| {
                curve(
                    dir * 0.139 + Y * 0.112,
                    dir * 0.144 + Y * 0.189,
                    Y * 0.19,
                    t,
                ) - Z * 0.01
            },
            0.0028,
            INK,
        );
    }
    bead(m, V(0., 0.191, -0.012), 0.014, BRASS);
    let p = V(0., 0.129, 0.136);
    bead(m, p, 0.029, BRASS);
    m.jewel(p + Z * 0.019, X * 0.021, Y * 0.023, Z * 0.009, INK);
    m.jewel(p + Z * 0.027, X * 0.009, Y * 0.013, Z * 0.003, EDGE);
}

fn straw(m: &mut Form) {
    brim(m, OAT, 0.23);
    m.lathe(
        -Z * 0.012,
        &[
            (0.078, 0.152, 0.138),
            (0.123, 0.137, 0.126),
            (0.178, 0.06, 0.062),
            (0.194, 0.016, 0.012),
        ],
        22,
        CREAM,
    );
    for i in 0..8 {
        let t = i as f32 / 8.;
        let r = 0.138 - 0.103 * t;
        piping(m, V(0., 0.118 + t * 0.071, -0.012), r, r * 0.94, 0.003, OAT);
    }
    piping(m, V(0., 0.107, -0.012), 0.145, 0.135, 0.015, COAT);
    let p = V(-0.108, 0.119, 0.095);
    for i in 0..6 {
        let dir = V((i as f32 * PI / 3.).cos(), (i as f32 * PI / 3.).sin(), 0.);
        m.oval(
            p + dir * 0.028,
            [dir * 0.027, dir.cross(Z) * 0.014, Z * 0.011],
            8,
            LINEN,
        );
    }
    bead(m, p + Z * 0.011, 0.022, BRASS);
}

fn hood(m: &mut Form) {
    m.ball(
        V(0., 0.031, -0.056),
        V(0.157, 0.162, 0.129),
        18,
        tinted(0xbf9aca, 1),
    );
    m.ball(V(-0.029, 0.13, -0.053), V(0.14, 0.08, 0.114), 14, COAT);
    for s in [-1., 1.] {
        let p = V(0.129 * s, -0.055, 0.059);
        let path = |t| curve(p, V(s * 0.165, 0.128, 0.081), V(0., 0.104, 0.126), t);
        thread(m, 12, path, 0.026, COAT);
        thread(m, 12, |t| path(t) + Z * 0.023, 0.006, CREAM);
        m.line(p, p - Y * 0.091, 0.005, CREAM);
        bead(m, p - Y * 0.091, 0.018, BRASS);
    }
    let pom = V(-0.097, 0.211, -0.06);
    m.ball(pom, V(0.05, 0.05, 0.05), 10, LINEN);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.;
        bead(m, pom + V(a.cos(), 0., a.sin()) * 0.03, 0.023, CREAM);
    }
}

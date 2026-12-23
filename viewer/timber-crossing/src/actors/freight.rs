use crate::{
    mesh::{CLOTH, Mesh, WOOD},
    vector::{V, X, Y, Z},
};

const HEX: [(f32, f32); 6] = [
    (0., 1.),
    (0.866, 0.5),
    (0.866, -0.5),
    (0., -1.),
    (-0.866, -0.5),
    (-0.866, 0.5),
];

pub(crate) fn billet(mesh: &mut Mesh, centre: V, axis: V, up: V, length: f32, radius: f32) {
    let side = up.cross(axis);
    let a = centre - axis * (length * 0.5);
    let b = centre + axis * (length * 0.5);
    for (i, (x, y)) in HEX.into_iter().enumerate() {
        let (next_x, next_y) = HEX[(i + 1) % HEX.len()];
        let u = (side * x + up * y) * radius;
        let v = (side * next_x + up * next_y) * radius;
        let bark = if y + next_y > 0. { 0xa47747 } else { 0x704831 };
        let cut = if i % 2 == 0 { 0xf0c78a } else { 0xdcb275 };
        mesh.quad([a + u, b + u, b + v, a + v], u + v, bark, WOOD);
        mesh.tri([a, a + u, a + v], -axis, cut, WOOD);
        mesh.tri([b, b + v, b + u], axis, cut, WOOD);
    }
}

fn pile(mesh: &mut Mesh, base: V, axis: V, count: u16) {
    let across = Y.cross(axis);
    // Eight visible billets keep the footprint fixed even for large authored stocks.
    for i in 0..count.min(8) {
        let layer = f32::from(i / 4);
        let slot = f32::from(i % 4) - 1.5;
        let centre =
            base + across * (slot * 0.142) + Y * (0.067 + 0.128 * layer) + axis * (slot * 0.037);
        billet(mesh, centre, axis, Y, 0.59 + 0.033 * slot, 0.065);
    }
}

pub(super) fn cache(mesh: &mut Mesh, log: V, size: V, shelter: V, count: u16) {
    let (axis, breadth) = if size.0 > size.2 {
        (X, size.2)
    } else {
        (Z, size.0)
    };
    let side = Y.cross(axis);
    let away = if (shelter - log).dot(side) > 0. {
        -side
    } else {
        side
    };
    pile(mesh, log + away * (breadth * 0.5 + 0.36), axis, count);
}

pub(super) fn depot(mesh: &mut Mesh, base: V, count: u16) {
    const BOARD: [u32; 5] = [0x855a3b, 0x966440, 0x8d5d3c, 0x9a6b45, 0x835938];
    for (row, colour) in BOARD.into_iter().enumerate() {
        mesh.block(
            base + Y * 0.016 + Z * ((row as f32 - 2.) * 0.19),
            V(1.25, 0.032, 0.181),
            colour,
            WOOD,
        );
    }
    for sign in [-1., 1.] {
        let edge = base + X * (sign * 0.506) + Y * 0.034;
        mesh.block(edge - Y * 0.001, V(0.215, 0.012, 0.925), 0x477b70, CLOTH);
        let mark = edge + Y * 0.007;
        mesh.tri(
            [
                mark - Z * 0.145 + X * (0.066 * sign),
                mark - X * (0.069 * sign),
                mark + Z * 0.145 + X * (0.066 * sign),
            ],
            Y,
            0xffdfa0,
            CLOTH,
        );
    }
    let pin = base + X * 0.53 - Z * 0.40;
    mesh.block(pin + Y * 0.18, V(0.032, 0.36, 0.032), 0x825632, WOOD);
    let sign = pin + V(-0.095, 0.309, 0.);
    mesh.block(sign, V(0.19, 0.097, 0.023), 0x477b70, CLOTH);
    for side in [-1., 1.] {
        let mark = sign + Z * (0.013 * side);
        mesh.tri(
            [
                mark + V(-0.043, 0.023, 0.),
                mark + V(0.043, 0.023, 0.),
                mark - Y * 0.027,
            ],
            Z * side,
            0xffdfa0,
            CLOTH,
        );
    }
    pile(mesh, base + Y * 0.032, Z, count);
}

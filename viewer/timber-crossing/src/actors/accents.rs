//! Only committed work can scatter chips. Bursts keep the contact's world
//! anchor when the worker moves on or an observer seeks into the middle.
use super::{freight, place};
use crate::{
    mesh::{Mesh, Noise, WOOD},
    performance::{CONTACT, Picture, ease},
    session::Session,
    structures,
    vector::{V, X, Y, Z},
};

pub(super) fn logging(mesh: &mut Mesh, game: &Session<'_>, picture: &Picture) {
    let world = &game.world;
    let (base, size) = place(game, world.tree);
    if let Some(cut) = picture.cut {
        let (log, sz) = place(game, world.log);
        structures::log(mesh, log, sz);
        if world.hauling.is_some() {
            freight::cache(mesh, log, sz, place(game, world.shelter).0, picture.cached);
        }
        let t = picture.time() - cut.tick as f32 - CONTACT;
        let r = size.0.min(size.2).min(0.42) * 0.53;
        let toward = (cut.from - base).unit();
        if t < 4.5 {
            let start = mesh.data.len();
            structures::tree(mesh, base, size, t >= 0.);
            if t > 0. {
                topple(&mut mesh.data[start..], base, -toward, t / 4.5);
            }
        }
        if t >= 0. {
            structures::roots(mesh, base, size, true);
            stump(mesh, base, r);
            chips(mesh, base + toward * (r * 0.91) + Y * 0.283, toward, t, 1.);
        }
    } else {
        structures::tree(mesh, base, size, false);
    }
    if let Some((tick, worker)) = picture.build {
        let aim = (place(game, world.shelter).0 - worker).unit();
        chips(
            mesh,
            worker + aim * 0.45 + Y * 0.26,
            -aim,
            picture.time() - tick as f32 - CONTACT,
            0.65,
        );
    }
}

fn stump(mesh: &mut Mesh, p: V, r: f32) {
    mesh.taper(p, p + Y * 0.15, [r * 1.25, r], 9, 0x704028, WOOD);
    for (i, (h, w, c)) in [
        (0.158, 0.93, 0xf3bb78),
        (0.159, 0.69, 0xc8874e),
        (0.160, 0.61, 0xffc67f),
        (0.161, 0.36, 0xc8874e),
        (0.162, 0.30, 0xf3bb78),
    ]
    .into_iter()
    .enumerate()
    {
        mesh.taper(p + Y * (h - 0.003), p + Y * h, [r * w; 2], 9 + i, c, WOOD);
    }
    for i in 0..8 {
        let q = p + Z.offset(i as f32 * 2.4) * (r + 0.14);
        mesh.stone(q, V(0.036, 0.022, 0.029), 4, 0xc29452, WOOD);
    }
}

fn topple(data: &mut [u8], base: V, away: V, phase: f32) {
    let dir = V(away.0, 0., away.2).unit();
    let dir = if dir.length() > 0.5 { dir } else { Z };
    let (s, c) = (1.46 * phase * phase).sin_cos();
    let hinge = base + Y * 0.15;
    let spin = |v: V| {
        let x = dir.dot(v);
        v + dir * (x * (c - 1.) + v.1 * s) + Y * (v.1 * (c - 1.) - x * s)
    };
    // The map's new obstacle is already at the authored log location.
    // Tip just the departing crown, leaving that collider and route alone.
    let (vertices, tail) = data.as_chunks_mut::<40>();
    debug_assert!(tail.is_empty());
    for vertex in vertices {
        let (words, _) = vertex.as_chunks_mut::<4>();
        let read = |i: usize| f32::from_ne_bytes(words[i]);
        let p = V(read(0), read(1), read(2));
        let n = V(read(3), read(4), read(5));
        let point = hinge + spin(p - hinge) + dir * (0.67 * phase.powi(4)) + Y * (0.034 * s);
        let values = [point.array(), spin(n).array()];
        for (word, &v) in words.iter_mut().zip(values.as_flattened()) {
            *word = v.to_ne_bytes();
        }
    }
}

fn chips(mesh: &mut Mesh, origin: V, out: V, age: f32, strength: f32) {
    if !(0.0..9.0).contains(&age) {
        return;
    }
    let mut random = Noise::seed(0x63a1_2fe1);
    for i in 0..30 {
        let t = (age - random.between(0., 0.64)) / 8.;
        let dir = out.offset(random.between(-1.96, 1.96));
        let speed = random.between(0.33, 1.04);
        let lift = random.between(0.82, 2.42);
        let spin = random.between(0., 6.) + random.between(-14., 14.) * t;
        let chip = random.between(0.009, 0.026) * strength;
        let colour = random.choice(&[0xffde8d, 0xfeb660, 0xffe3aa, 0x974727, 0xdc7932]);
        let p = origin + dir * (speed * t * strength) + Y * ((lift * strength - 4.9 * t) * t);
        if t < 0. || p.1 < 0.008 {
            continue;
        }
        let tangent = X.offset(spin);
        let side = Y.cross(tangent);
        let axis = side * spin.sin() + Y * spin.cos();
        let r = chip * (1. - ease((age - 4.) / 5.));
        let length = if i % 3 == 0 { 3.4 } else { 1.65 };
        mesh.box_axes(
            p,
            tangent * r,
            axis * (r * length),
            tangent.cross(axis) * (0.49 * r),
            colour,
            WOOD,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_falling_crown_rotates_normals_and_preserves_vertex_pigments() {
        let mut mesh = Mesh::default();
        let base = V(2., 0., -3.);
        let hinge = base + Y * 0.15;
        mesh.vertex(hinge, Y, V::rgb(0x562718), WOOD);
        mesh.vertex(hinge + Y, Y, V::rgb(0x438151), crate::mesh::PLANT);
        let before = mesh.data.clone();
        topple(&mut mesh.data, base, X, 0.8);
        let (vertices, tail) = mesh.data.as_chunks::<40>();
        assert!(tail.is_empty());
        assert_eq!(vertices.len(), 2);
        let mut points = [V::default(); 2];
        let (s, c) = (1.46_f32 * 0.8 * 0.8).sin_cos();
        let up = V(s, c, 0.);
        for (i, vertex) in vertices.iter().enumerate() {
            let (words, _) = vertex.as_chunks::<4>();
            let load = |n: usize| f32::from_ne_bytes(words[n]);
            points[i] = V(load(0), load(1), load(2));
            let normal = V(load(3), load(4), load(5));
            assert!((normal - up).length() < 1e-6);
            assert_eq!(&vertex[24..], &before[i * 40 + 24..(i + 1) * 40]);
        }
        assert!((points[1] - points[0] - up).length() < 1e-6);
    }
}

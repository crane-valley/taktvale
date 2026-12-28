use crate::{
    content,
    draws::Draws,
    instances::{Halves, Moving},
    mesh::{Geometry, Mesh, NewBank},
    mips::{Item, Mips},
    shadow::{Cubes, Directional},
    temporal::Temporal,
    view::*,
};
use taktvale_gpu::*;
use taktvale_gpu_null::{Config, NullDevice};

const EYE: Axes = Axes {
    at: [1., 2., 3.],
    right: [1., 0., 0.],
    up: [0., 1., 0.],
    ahead: [0., 0., -1.],
};

fn close(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn views_follow_the_conventions() {
    let rows = EYE.perspective([0.5, 0.25], 0.5, 50.);
    let seen = |x: f32, y: f32, z: f32| project(&rows, [1. + x, 2. + y, 3. - z]);
    assert!((seen(0., 0., 0.5)[2] - 1.).abs() < 1e-4 && seen(0., 0., 50.)[2].abs() < 1e-4);
    // Right and up on screen are a larger u and a smaller v.
    assert!(close(&seen(4., 2., 8.)[..2], &[1., 0.]));
    let moved = project(&jittered(&rows, [0.5, 0.25], [100, 50]), [1., 2., -5.]);
    assert!(close(&moved[..2], &[0.5 + 0.5 / 100., 0.5 + 0.25 / 50.]));

    let flat = EYE.parallel(8., 20.);
    assert!(close(&project(&flat, [5., 6., -7.]), &[1., 0., 0.]));
    assert!(close(&project(&flat, [-3., -2., 13.]), &[0., 1., 1.]));
}

#[test]
fn a_frustum_keeps_what_it_shows() {
    let f = Frustum::of(&EYE.perspective([1., 1.], 0.5, 50.));
    let ahead = |x: f32, z: f32| [1. + x, 2., 3. - z];
    assert!(f.touches(ahead(0., 10.), 0.1) && f.touches(ahead(-9., 10.), 0.1));
    assert!(!f.touches(ahead(-12., 10.), 0.1) && f.touches(ahead(-12., 10.), 2.));
    assert!(!f.touches(ahead(0., 0.2), 0.1) && !f.touches(ahead(0., 51.), 0.5));
}

#[test]
fn the_faces_of_a_cube_agree_with_a_cube_lookup() {
    // Major axis, then u and v as every API defines them for a direction.
    let lookup = |[x, y, z]: Point| {
        let (a, face, s, t) = if x.abs() >= y.abs() && x.abs() >= z.abs() {
            if x > 0. {
                (x, 0, -z, -y)
            } else {
                (-x, 1, z, -y)
            }
        } else if y.abs() >= z.abs() {
            if y > 0. { (y, 2, x, z) } else { (-y, 3, x, -z) }
        } else if z > 0. {
            (z, 4, x, -y)
        } else {
            (-z, 5, -x, -y)
        };
        (face, [s / a * 0.5 + 0.5, t / a * 0.5 + 0.5])
    };
    let at = [3., 1., -2.];
    for i in 0..400 {
        let f = i as f32;
        let d = unit([(f * 1.7).sin(), (f * 0.9).cos(), (f * 2.3).sin() + 0.01]);
        let (face, uv) = lookup(d);
        let p = std::array::from_fn(|k| at[k] + d[k] * 4.);
        let [u, v, z] = project(&cube_face(at, face, 1., 0.2, 9.), p);
        assert!(close(&[u, v], &uv), "face {face}: {u} {v} is not {uv:?}");
        assert!((0. ..1.).contains(&z));
    }
}

#[test]
fn moving_instances_remember_one_frame() {
    let mut m = Moving::new(Halves::new(100, 10));
    let first = m.follow(&[4, 4, 7]);
    assert_eq!(first, [110, 111, 112], "new ones stand still");
    assert_eq!(m.follow(&[3, 4, 4, 7, 7]), [100, 110, 111, 103, 104]);
    assert_eq!(m.follow(&[4, 4, 7]), [101, 102, 112]);
    assert_eq!(m.halves.end(), 120);
}

#[test]
fn neighbours_become_one_draw_and_a_full_stream_drops() {
    let mut d = NullDevice::new(Config::default()).unwrap();
    let mut loader = d.loader().unwrap();
    let geometry = Geometry {
        stride: 12,
        vertices: vec![0; 48],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let mesh = |parts: [std::ops::Range<u32>; 2]| Mesh {
        geometry: 0,
        parts: parts.to_vec(),
        low: [0.; 3],
        high: [2.; 3],
    };
    let new = NewBank::load(&mut loader, &[geometry]).unwrap();
    let loaded = loader.finish().unwrap();
    let bank = new.adopt(
        &d.adopt(loaded).unwrap(),
        vec![mesh([0..3, 3..6]), mesh([0..6, 6..6])],
    );
    assert_eq!(
        (bank.meshes[0].centre(), bank.meshes[0].radius()),
        ([1.; 3], 3f32.sqrt())
    );

    let mut draws = Draws::new(5);
    let a = draws.gather([(0, 9), (0, 8), (1, 7)].into_iter());
    let b = draws.gather([(1, 6)].into_iter());
    let c = draws.gather([(1, 5), (1, 4)].into_iter());
    assert_eq!((draws.len(), draws.dropped), (5, 1));
    assert!(draws.any(&a, &bank, 1) && !draws.any(&b, &bank, 1) && draws.any(&c, &bank, 0));
    draws.clear();
    assert!(draws.is_empty() && draws.dropped == 0);
}

#[test]
fn a_wave_touches_a_part_of_the_moon_map() {
    let mut d = NullDevice::new(Config::default()).unwrap();
    let moon = Directional::new(&mut d, 6144, Format::D32Float).unwrap();
    assert_eq!(moon.side(), 4096);
    let view = EYE.parallel(8., 20.);
    let whole = Rect {
        x: 1024,
        y: 1024,
        w: 2048,
        h: 2048,
    };
    assert_eq!(moon.around(&view, EYE.at, 2.), Some(whole));
    assert_eq!(
        moon.around(&view, [5., 2., 3.], 1.),
        Some(Rect {
            x: 3584,
            y: 1536,
            w: 512,
            h: 1024
        })
    );
    assert_eq!(moon.around(&view, [9., 2., 3.], 1.), None);
}

#[test]
fn lights_keep_their_cubes_and_take_turns() {
    let mut d = NullDevice::new(Config::default()).unwrap();
    let mut cubes: Cubes<u32> = Cubes::new(&mut d, 16, 4, Format::D16Unorm).unwrap();
    let all = [Some(0), Some(1), Some(2), Some(3), None];
    assert_eq!(
        cubes.assign(&[5, 6, 7, 8, 9], |_| false, 2),
        (all.to_vec(), vec![0, 1, 2, 3])
    );
    cubes.drawn([0, 1, 3]);
    let (places, now) = cubes.assign(&[8, 5, 6, 7], |_| true, 2);
    assert_eq!(places, [Some(3), Some(0), Some(1), Some(2)]);
    assert_eq!(now, [3, 1, 2]);
    cubes.drawn([2]);
    assert_eq!(cubes.assign(&[8, 5, 6, 7], |_| true, 2).1, [2, 3]);
    assert_eq!(
        cubes.assign(&[8, 4], |_| false, 2),
        (vec![Some(3), Some(0)], vec![1])
    );
    cubes.reset();
    assert_eq!(cubes.assign(&[8], |_| false, 2), (vec![Some(0)], vec![0]));
}

#[test]
fn the_jitter_stays_inside_the_pixel_and_repeats() {
    let mut t = Temporal::new(16);
    assert!(t.is_cut());
    let mut seen = vec![];
    for _ in 0..32 {
        seen.push(t.jitter());
        t.done()
    }
    assert!(!t.is_cut() && seen[..16] == seen[16..]);
    assert!(seen.iter().flatten().all(|j| j.abs() <= 0.5));
    let mean = |k: usize| seen[..16].iter().map(|j| j[k]).sum::<f32>() / 16.;
    assert!(mean(0).abs() < 0.06 && mean(1).abs() < 0.06);
}

#[test]
fn mips_are_filled_also_where_there_is_only_one() {
    let mut d = NullDevice::new(Config::default()).unwrap();
    let mips = Mips::new(&mut d, &[]).unwrap();
    let uses = TextureUse::SAMPLED | TextureUse::COPY_TARGET;
    let flat = TextureDesc::flat("paint", Format::Rgba8Srgb, [16, 16], uses);
    let descs = [1, 5].map(|mips| TextureDesc { mips, ..flat });
    let textures = descs.map(|desc| d.create_texture(&desc).unwrap());
    let recording = d.record().unwrap();
    let mut c = recording.commands().unwrap();
    for texture in textures {
        let change = |before, after| Barrier::Texture {
            texture,
            mips: (0, 1),
            layers: (0, 1),
            before,
            after,
        };
        c.barriers(&[change(Access::NONE, Access::COPY_TARGET)]);
        let mut copies = c.copies("paint", None);
        copies.write_texture(TexturePart::whole(texture), [16, 16], 64, &[0; 1024]);
        c = copies.end();
        c.barriers(&[change(Access::COPY_TARGET, Access::SAMPLED_COMPUTE)])
    }
    let done = c.finish();
    recording.submit([done]).unwrap();
    for after in [Access::SAMPLED_COMPUTE, Access::SAMPLED_FRAGMENT] {
        let items = [0, 1].map(|i| Item {
            texture: textures[i],
            desc: descs[i],
            after,
        });
        let first = if after == Access::SAMPLED_COMPUTE {
            0
        } else {
            1
        };
        mips.fill(&mut d, &items[..2 - first]).unwrap();
    }
}

#[test]
fn a_texture_is_loaded_with_all_its_mips() {
    let mut d = NullDevice::new(Config::default()).unwrap();
    let mut loader = d.loader().unwrap();
    let flat = TextureDesc::flat("paint", Format::Astc6x6Srgb, [64, 64], TextureUse::SAMPLED);
    let desc = TextureDesc {
        layers: 3,
        mips: 7,
        ..flat
    };
    let blank = vec![0; desc.format.bytes(desc.size) as usize];
    let mut asked = 0;
    let image = |_, _| {
        asked += 1;
        &blank[..]
    };
    content::texture(
        &mut loader,
        &desc,
        Access::SAMPLED_FRAGMENT,
        desc.mips,
        image,
    )
    .unwrap();
    let loaded = loader.finish().unwrap();
    d.adopt(loaded).unwrap();
    assert_eq!((asked, d.bytes()), (21, desc.bytes()));
}

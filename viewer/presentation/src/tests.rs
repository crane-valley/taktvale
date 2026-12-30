use super::{
    actors::{Walker, traveller},
    basin,
    math::{Camera, Lens, V, View, X, Y, Z},
    mesh::Mesh,
    rig::{Book, Draw},
    wind::Volume,
};

#[test]
fn floating_tints_preserve_dark_details_and_packed_geometry() {
    let hex = 0x25496a;
    let rgb = V::rgb(hex);
    let size = V(2., 3., 4.);
    let mut packed = Mesh::default();
    packed.tri([X, Y, Z], X, hex, 1.);
    packed.quad([X, Y, -X, -Y], Z, hex, 2.);
    packed.block(X, size, hex, 3.);
    packed.box_axes(X, Z, X, Y, hex, 4.);
    packed.rod(X, Y, 0.3, hex, 5.);
    packed.taper(Y, Z, [0., 1.], 7, hex, 6.);
    packed.stone(Z, size, 4, hex, 7.);
    packed.halo(X, X, Z, 0.42, hex, 3.);
    packed.outline(-size, size, hex, 0.05);
    let mut exact = Mesh::default();
    exact.tri_rgb([X, Y, Z], X, rgb, 1.);
    exact.quad_rgb([X, Y, -X, -Y], Z, rgb, 2.);
    exact.block_rgb(X, size, rgb, 3.);
    exact.box_axes_rgb(X, Z, X, Y, rgb, 4.);
    exact.rod_rgb(X, Y, 0.3, rgb, 5.);
    exact.taper_rgb(Y, Z, [0., 1.], 7, rgb, 6.);
    exact.stone_rgb(Z, size, 4, rgb, 7.);
    exact.halo_rgb(X, X, Z, 0.42, rgb, 3.);
    exact.outline_rgb(-size, size, rgb, 0.05);
    assert!(exact.data == packed.data);

    let dim = V::srgb(0x010203);
    assert_eq!(dim.to_rgb8(), 0);
    exact.data.clear();
    exact.block_rgb(X, size, dim, 3.);
    assert_eq!(exact.count(), 36);
    exact.halo_rgb(X, X, Z, 0.42, dim, 3.);
    assert_eq!(exact.count(), 36 + 32 * 6);
    exact.outline_rgb(-size, size, dim, 0.05);
    assert!(exact.count() > 36 + 32 * 6);
    let (vertices, tail) = exact.data.as_chunks::<40>();
    assert!(tail.is_empty());
    for vertex in vertices {
        assert_eq!(
            vertex[24..36],
            dim.array().map(f32::to_ne_bytes).as_flattened()[..]
        );
    }
}

#[test]
fn stage_rows_match_projection_and_depth_planes() {
    let lens = Lens {
        eye: V(2., 1., -3.),
        right: Z,
        up: Y,
        forward: X,
        aspect: 16. / 9.,
        focal: 1.7,
    };
    let clip = lens.clip();
    let project = |p: V| {
        let [x, y, z, w] = clip.map(|[a, b, c, d]| V(a, b, c).dot(p) + d);
        ((x / w + 1.) * 0.5, (1. - y / w) * 0.5, z / w)
    };
    for p in [V(8., 3., -2.), V(3., 1., -3.), V(22., -1., -5.)] {
        let (x, y, z) = project(p);
        let (u, v) = lens.project(p).unwrap();
        assert!((x - u).abs() < 1e-6 && (y - v).abs() < 1e-6);
        assert!((0. ..=1.).contains(&z));
    }
    for (depth, expected) in [(Lens::NEAR, 0.), (Lens::FAR, 1.)] {
        let (_, _, z) = project(lens.eye + lens.forward * depth);
        assert!((z - expected).abs() < 1e-5);
    }
}

#[test]
fn a_ray_leads_back_to_every_projected_point() {
    let mut camera = Camera::new(View::Orbit);
    camera.orbit(1.1, 0.4);
    let lens = camera.lens(V(3., 0., -2.), V::default(), 16. / 9.);
    for p in [V(3., 0., -2.), V(5.5, 0., 1.), V(1., 1.4, -4.)] {
        let way = lens.ray(lens.project(p).unwrap());
        let miss = lens.eye + way * (p - lens.eye).dot(way) - p;
        assert!(miss.dot(miss) < 1e-8, "{miss:?}");
    }
}

#[test]
fn traveller_rig_works_without_encounter_assets() -> anyhow::Result<()> {
    let book = Book::travellers()?;
    let air = Volume::default();
    let mut mesh = Mesh::default();
    traveller(
        &mut mesh,
        &Walker {
            feet: V(0., 1., -2.),
            time: 0.25,
            lower: 0.,
            yaw: 0.3,
            stride: 0.75,
            air: false,
            cloak: 0xa83228,
            swing: 0.,
            blade_tip: None,
        },
    );
    let batch = book.batch(&mesh, &air)?;
    assert!(batch.vertices > 0 && !batch.tiles.is_empty());
    assert_eq!(batch.poses.len(), mesh.draws.len() * 112);
    mesh.draws
        .push(Draw::new("bell", V::default(), [X, Y, Z], [0; 3]));
    assert!(book.batch(&mesh, &air).is_err());
    Ok(())
}

#[test]
fn ground_at_negative_cells_uses_the_drawn_diagonal() {
    let height = |i: i32, j: i32| (i * j) as f32;
    assert_eq!(basin::interpolate(-2., -1., height), 2.);
    assert_eq!(basin::interpolate(-1.75, -0.75, height), 1.25);
    assert_eq!(basin::interpolate(-1.25, -0.25, height), 0.25);
    assert_eq!(basin::interpolate(-1.25, -0.75, height), 0.75);
}

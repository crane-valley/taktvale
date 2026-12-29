use super::{
    actors::{Walker, traveller},
    basin,
    math::{Camera, Lens, V, View, X, Y, Z},
    mesh::Mesh,
    rig::{Book, Draw},
    wind::Volume,
};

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

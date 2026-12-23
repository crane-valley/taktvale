use super::*;
use crate::{
    journey::Trip,
    math::{X, Z},
    wind::{Volume, Weather},
};
use taktvale_action::frontier::Game;

fn fixtures() -> (Vec<Landmark>, Mission) {
    let scene: Value =
        serde_json::from_slice(include_bytes!("../../examples/low-tide/scene.json")).unwrap();
    let project: Value =
        serde_json::from_slice(include_bytes!("../../examples/low-tide/campaign.json")).unwrap();
    let bytes = serde_json::to_vec(&project["missions"][0]["mission"]).unwrap();
    (
        serde_json::from_value(scene["landmarks"].clone()).unwrap(),
        Mission::read(&bytes).unwrap(),
    )
}

#[test]
fn presentation_only_on_the_selected_map_and_one_solid_anchor() {
    let (marks, mut mission) = fixtures();
    Landmark::check_all(&[], false).unwrap();
    Landmark::check_all(&marks, true).unwrap();
    assert!(Landmark::check_all(&marks, false).is_err());
    let mut a = marks[0].clone();
    let mut b = marks[1].clone();
    use std::slice::from_ref as single;
    Landmark::check_map(&marks, &mission).unwrap();
    assert!(marks[2].base(&mission).is_none());
    b.at = a.at;
    assert!(Landmark::check_all(&[a.clone(), b.clone()], true).is_err());
    b.land_seed += 1;
    Landmark::check_all(&[a.clone(), b.clone()], true).unwrap();
    b.id.clone_from(&a.id);
    assert!(Landmark::check_all(&[a.clone(), b], true).is_err());
    let cell = a.at;
    a.at = [i32::MIN, i32::MAX];
    assert!(Landmark::check_map(single(&a), &mission).is_err());
    assert!(a.base(&mission).is_none());
    let index = mission
        .land
        .props
        .iter()
        .position(|p| p.at == cell)
        .unwrap();
    a.at = cell;
    let rock = mission.land.props[index];
    mission.land.props.push(rock);
    assert!(Landmark::check_map(single(&a), &mission).is_err());
    mission.land.props.pop();
    mission.land.props[index].kind = PropKind::Pine;
    assert!(Landmark::check_map(single(&a), &mission).is_err());
    mission.land.props[index] = rock;
    mission.land.props[index].at = [200, 0];
    a.at = [200, 0];
    assert!(mission.land.contains(a.at));
    assert!(Landmark::check_map(single(&a), &mission).is_err());
}

#[test]
fn author_bounds_and_strict_fields() {
    let (marks, _) = fixtures();
    let mut list: Vec<_> = (0..17)
        .map(|n| Landmark {
            id: format!("pier-{n}"),
            at: [n, -1],
            ..marks[0].clone()
        })
        .collect();
    Landmark::check_all(&list[..16], true).unwrap();
    assert!(Landmark::check_all(&list, true).is_err());
    list.truncate(1);
    list[0].yaw_degrees = 361;
    assert!(Landmark::check_all(&list, true).is_err());
    list[0].yaw_degrees = -360;
    Landmark::check_all(&list, true).unwrap();
    for name in ["", "Not-an-id", "a/b", "abcdefghijklmnopqrstuvwxyzaaa"] {
        list[0].id = name.into();
        assert!(Landmark::check_all(&list, true).is_err());
    }
    let mut v = json!(&marks[0]);
    v["size"] = json!(2);
    assert!(serde_json::from_value::<Landmark>(v).is_err());
}

#[test]
fn tower_stops_the_camera_and_reports_its_anchor() {
    let (marks, mission) = fixtures();
    let beacon = &marks[0];
    let base = beacon.base(&mission).unwrap();
    let eye = base + Y * 7. + Z * 5.;
    let ray = -Z * 10.;
    let lens = Lens {
        eye,
        right: X,
        up: Y,
        forward: -Z,
        aspect: 1.,
        focal: 1.,
    };
    let result = beacon.inspect(&mission, lens).unwrap();
    assert_eq!(result["base_m"], json!(base.array()));
    assert_eq!(result["focus_uv"][0], 0.5);
    assert!(result["shore_cm"].as_i64().unwrap() > 0);
    assert!(
        beacon
            .inspect(&mission, Lens { forward: Z, ..lens })
            .unwrap()["focus_uv"]
            .is_null()
    );
    let game = Game::new(mission).unwrap();
    let trip = Trip::new(&game, 0).unwrap();
    assert!(trip.clearance(eye, ray) > 5.);
    assert!(trip.clearance_with(eye, ray, &marks) < 4.);
}

fn vertices(mesh: &Mesh) -> impl Iterator<Item = V> + '_ {
    assert_eq!(mesh.data.len() % 120, 0);
    assert!(
        mesh.data
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| f32::from_ne_bytes(*v).is_finite())
    );
    mesh.data.as_chunks::<40>().0.iter().map(|v| {
        let val = |i: usize| f32::from_ne_bytes(v[i..i + 4].try_into().unwrap());
        V(val(0), val(4), val(8))
    })
}

#[test]
fn animated_parts_rebuild_at_the_same_tick_with_bounded_geometry() {
    let (mut marks, mission) = fixtures();
    for item in &mut marks[..2] {
        item.signal = None;
        let base = item.base(&mission).unwrap();
        let mut masonry = Mesh::default();
        item.paint_base(&mut masonry, base);
        assert!(
            (masonry.count() as usize) <= Landmark::MAX_BASE_VERTICES,
            "{}",
            masonry.count()
        );
        assert!(vertices(&masonry).any(|at| at.1 > base.1 + 7.));
        let mut wind = Volume::default();
        wind.refresh_tick(Weather::read("breeze").unwrap(), 28, base, &[]);
        let draw = |tick, field: &Volume| {
            let mut out = Mesh::default();
            item.animate(&mut out, base, tick, &Default::default(), field, 0);
            out
        };
        let a = draw(28, &wind);
        assert_ne!(a.data, draw(49, &wind).data);
        assert_eq!(a.data, draw(28, &wind).data);
        assert!(a.count() > 0 && a.count() < 4096);
        if let Some((hub, half)) = item.sail_bounds(base) {
            assert!(a.lights.is_empty());
            assert_eq!(a.data, draw(28 + 552, &wind).data);
            for tick in (0..138).step_by(7) {
                for p in vertices(&draw(tick, &wind)) {
                    let d = p - hub;
                    assert!(d.0.abs() <= half.0 && d.1.abs() <= half.1 && d.2.abs() <= half.2);
                }
            }
        } else {
            assert_eq!(a.lights.len(), 1);
            assert!(vertices(&a).all(|pos| pos.1 <= base.1 + item.height()));
            assert_eq!(a.data, draw(28 + 90, &wind).data);
            assert_ne!(a.data, draw(28, &Volume::default()).data);
        }
    }
}

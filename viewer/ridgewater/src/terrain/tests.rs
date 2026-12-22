use super::*;

#[test]
fn preserve_one_unit_at_both_extremes_and_across_a_chart_change() {
    for anchor in [-262140, -20, 0, 262140] {
        let x = anchor * 4096;
        let at = [x + 1, x - 1];
        let a = Chart::around(at, 3);
        assert_eq!(a.origin, [anchor; 2]);
        let feet = a.feet(at);
        assert_eq!([feet.0, feet.2], [1. / 4096., -1. / 4096.]);
        let b = Chart {
            origin: [anchor + 20, anchor - 20],
            ..a
        };
        let other = b.feet(at);
        assert_eq!([feet.0, feet.2], [other.0 + 20., other.2 - 20.]);
        assert_eq!(feet.1, other.1);
        assert_eq!(a.key(0, 0), b.key(-20, 20));
    }
    assert_eq!(Chart::around([-40961, -40960], 3).origin, [-20, 0]);
}

#[test]
fn the_world_edge_has_a_bounded_district_and_no_partial_triangles() {
    let at = [-4096 * 64 * 4096, 4097 * 64 * 4096 - 1];
    let chart = Chart::around(at, u32::MAX);
    let mesh = chart.district().unwrap();
    assert_eq!(mesh.count() % 3, 0);
    assert!(mesh.count() <= VERTEX_LIMIT);
    assert!(
        mesh.data
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&word| f32::from_le_bytes(word).is_finite())
    );
}

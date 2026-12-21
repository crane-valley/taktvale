use super::*;
use std::collections::BTreeMap;

fn plan() -> Plan {
    Plan::parse(include_bytes!("../../../../scenes/heron.json"))
        .unwrap()
        .0
}

fn slots() -> Vec<Finish> {
    ["default", "red"]
        .into_iter()
        .map(|s| Finish {
            name: s.into(),
            rgb: [255, 32, 0],
            surface: Surface::Glaze,
        })
        .collect()
}

const QUAD: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\n";

#[test]
fn resolves_relative_indices_and_preserves_attribute_splits() -> Result<()> {
    let parse = |text: &str| object::parse(&format!("mtllib ./absent.mtl\n{QUAD}{text}"), &slots());
    let smooth = parse("s on\nf -4 -3 -2\nf 2 4 3")?;
    assert_eq!(smooth.vertices.len(), 4);
    assert!(smooth.vertices.iter().all(|v| v.n == Z));
    for pair in [
        "s 1\nf 1 2 3\ns 2\nf 2 4 3",
        "s off\nf 1 2 3\nf 2 4 3",
        "s on\nf 1 2 3\nusemtl red\nf 2 4 3",
        "vn 0 0 2\nvn 0 0 1\nf 1//1 2//1 3//1\nf 2//2 4//-1 3//-1",
        "s 4\nvt 0 1\nvt 1 0\nf 1/1 2/1 3/1\nf 2/2 4/2 3/2",
    ] {
        let model = parse(pair)?;
        assert_eq!(model.vertices.len(), 6);
        assert!(model.vertices.iter().all(|v| v.n == Z));
        let piece = reduce::simplify(model.faces.clone(), &model.vertices, &[false; 6], [10., 5.])?;
        assert_eq!(piece.base, model.faces);
    }
    assert_eq!(parse("vn 0 0 -1\nf 1//1 2 3")?.vertices[0].n, -Z);
    Ok(())
}

#[test]
fn area_weighted_normals_cross_uv_and_material_splits_only_within_a_group() -> Result<()> {
    let source = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 2\nvt 0 0\nvt 1 0\ns 7\nf 1/1 2/1 3/1\n";
    let expected = (Z + Y * 2.).unit();
    for split in [
        "f 2/2 1/2 4/2",
        "usemtl red\nf 2/1 1/1 4/1",
        "usemtl red\nf 2/2 1/2 4/2",
    ] {
        let m = object::parse(&format!("{source}{split}"), &slots())?;
        assert_eq!(m.vertices.len(), 6);
        for i in [0, 1, 3, 4] {
            assert!((m.vertices[i].n - expected).length() < 1e-6);
        }
        assert_eq!(m.vertices[2].n, Z);
        assert_eq!(m.vertices[5].n, Y);
    }
    for change in ["s off", "s 8"] {
        let m = object::parse(&format!("{source}{change}\nf 2/2 1/2 4/2"), &slots())?;
        assert!(m.vertices[..3].iter().all(|v| v.n == Z));
        assert!(m.vertices[3..].iter().all(|v| v.n == Y));
    }
    Ok(())
}

#[test]
fn rejects_bad_records_before_building_pages() {
    for line in [
        "",
        "v NaN 0 0",
        "v 0 0 inf",
        "vn 0 0 0",
        "s -1",
        "usemtl missing",
        "p 1",
        "f 1 2 4 3",
        "f 0 2 3",
        "f -5 2 3",
        "f 1 2 5",
        "f 1 1 2",
        "f 1/ 2 3",
        "f 1///4 2 3",
        "f 1//-1 2 3",
        "f 1/1 2 3",
        "f 1 2// 3",
        "f 1 2 3\ncall file.obj",
        "s on\nf 1 2 3\nf 3 2 1",
    ] {
        assert!(
            object::parse(&format!("{QUAD}{line}"), &slots()).is_err(),
            "{line}"
        );
    }
    assert!(object::parse(&format!("{QUAD}f 1 2 3"), &plan().materials).is_err());
    assert!(object::parse(&format!("{QUAD}f 1 2 3\n#{}", "a".repeat(4096)), &slots()).is_err());
}

#[test]
fn validates_plans_bounds_and_transform_precision() -> Result<()> {
    let original: Value = serde_json::from_slice(include_bytes!("../../../../scenes/heron.json"))?;
    for (path, bad) in [
        ("/version", json!(0)),
        ("/scene", json!("none")),
        ("/cluster_triangles", json!(8193)),
        ("/max_displacement_m", json!([0.1, 0.1])),
        ("/materials/0/name", json!("../escape")),
        (
            "/materials/1/name",
            original["materials"][0]["name"].clone(),
        ),
        ("/materials/0/surface", json!("unknown")),
        ("/instances", json!([])),
        ("/instances/0/scale", json!(-1)),
        ("/instances/0/position", json!([0, 0, -481])),
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(path).unwrap() = bad;
        assert!(
            Plan::parse(&serde_json::to_vec(&changed)?).is_err(),
            "{path}"
        );
    }
    let mut p = plan();
    p.instances[0].position = [455.; 3];
    p.instances[0].scale = 0.001;
    let mut mesh = Mesh::default();
    for obj in [
        "v 0 0 0\nv 0.001 0 0\nv 0 0.001 0\nf 1 2 3",
        "v 0 0 0\nv 999999 0 0\nv 0 1 0\nf 1 2 3",
    ] {
        let model = object::parse(obj, &slots())?;
        assert!(add(&mut mesh, &p, model).is_err());
        assert_eq!(mesh.count(), 0);
    }
    Ok(())
}

fn grid(n: u32) -> Model {
    let mut m = Model {
        vertices: vec![],
        faces: vec![],
    };
    for y in 0..=n {
        for x in 0..=n {
            let p = V(x as f32 * 0.04, y as f32 * 0.04, 0.);
            m.vertices.push(Sample {
                p,
                n: Z,
                material: 0,
            });
            if x < n && y < n {
                let a = y * (n + 1) + x;
                let b = a + n + 1;
                m.faces.extend([[a, a + 1, b], [b, a + 1, b + 1]]);
            }
        }
    }
    m
}
fn edges(faces: &[Face]) -> BTreeMap<(u32, u32), i32> {
    let mut result = BTreeMap::new();
    for &[a, b, c] in faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            *result.entry((i.min(j), i.max(j))).or_default() += if i < j { 1 } else { -1 };
        }
    }
    result.retain(|_, v| *v != 0);
    result
}

#[test]
fn independently_selected_neighbours_keep_every_cut_and_surface_winding() -> Result<()> {
    let model = grid(40);
    let perimeter = edges(&model.faces);
    assert_eq!(perimeter.len(), 160);
    let groups = reduce::partition(model.faces.clone(), &model.vertices, 480);
    assert_eq!(groups.len(), 8);
    let shared = reduce::shared_vertices(&groups, model.vertices.len());
    let mut mixed = vec![vec![]; 3];
    for (i, faces) in groups.into_iter().enumerate() {
        let limits = [0.18, 0.075];
        let piece = reduce::simplify(faces.clone(), &model.vertices, &shared, limits)?;
        let repeat = reduce::simplify(faces.clone(), &model.vertices, &shared, limits)?;
        assert_eq!(piece.base, repeat.base);
        assert_eq!(piece.middle, repeat.middle);
        assert_eq!(piece.error, repeat.error);
        assert!(piece.base.len() < piece.middle.len() && piece.middle.len() < piece.fine.len());
        assert!(
            piece
                .error
                .iter()
                .zip(limits)
                .all(|(&error, limit)| error > 0. && error <= limit)
        );
        for (j, set) in [&piece.base, &piece.middle, &piece.fine]
            .into_iter()
            .enumerate()
        {
            assert_eq!(edges(set), edges(&faces));
            for &f in set {
                let [a, b, c] = f.map(|k| model.vertices[k as usize].p);
                assert!((b - a).cross(c - a).dot(Z) > 0.);
            }
            mixed[(i + j) % 3].extend_from_slice(set);
        }
        let fixed = reduce::simplify(faces.clone(), &model.vertices, &shared, [0.03, 0.01])?;
        assert_eq!(fixed.error, [0.; 2]);
        assert_eq!(fixed.base, faces);
    }
    for result in mixed {
        assert_eq!(edges(&result), perimeter);
    }
    Ok(())
}

#[test]
fn imported_detail_survives_indexed_cooking_and_scale_limits() -> Result<()> {
    let mut p = plan();
    p.instances.push(Instance {
        name: "twin".into(),
        position: [1., 2., 3.],
        yaw_deg: 90.,
        scale: 2.,
    });
    let mut m = Mesh {
        build: Some(Build::new(true)),
        ..Mesh::default()
    };
    m.sky();
    let info = add(&mut m, &p, grid(24))?;
    assert_eq!(info["fine_triangles"], 2304);
    assert!(info["base_triangles"].as_u64().unwrap() < 2304);
    assert_eq!(info["instances"].as_array().unwrap().len(), 2);
    for item in info["instances"].as_array().unwrap() {
        for (limit, value) in p
            .max_displacement_m
            .into_iter()
            .zip(item["max_displacement_m"].as_array().unwrap())
        {
            assert!(value.as_f64().unwrap() <= f64::from(limit));
        }
    }
    cook::check_mesh(&m)?;
    Ok(())
}

#[test]
fn pins_a_foreign_face_inside_a_locally_closed_patch() -> Result<()> {
    let model = grid(12);
    let plain = reduce::simplify(
        model.faces.clone(),
        &model.vertices,
        &vec![false; model.vertices.len()],
        [1., 0.25],
    )?;
    let surviving: BTreeSet<_> = plain.base.iter().flatten().copied().collect();
    let removed = *model
        .faces
        .iter()
        .flatten()
        .find(|&id| !surviving.contains(id))
        .unwrap();
    let face = *model.faces.iter().find(|f| f.contains(&removed)).unwrap();
    let shared = reduce::shared_vertices(&[model.faces.clone(), vec![face]], model.vertices.len());
    let joined = reduce::simplify(model.faces, &model.vertices, &shared, [1., 0.25])?;
    for &id in &face {
        assert!(joined.base.iter().any(|f| f.contains(&id)));
        assert!(joined.middle.iter().any(|f| f.contains(&id)));
    }
    Ok(())
}

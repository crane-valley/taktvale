use super::*;
#[test]
fn canonical_profiles_edit_only_one_field_and_round_trip() -> Result<()> {
    let r = Recipe::read(SAMPLE)?;
    assert_eq!(r.text().as_bytes(), SAMPLE);
    let e = r.edit("moss", "mesh_per_m2", "128")?;
    assert_eq!(
        e.text()
            .lines()
            .zip(r.text().lines())
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    assert_eq!(
        r.diff(&e),
        json!({"changes":[{"layer":"moss","field":"mesh_per_m2","before":54.0,"after":128.0}]})
    );
    assert_eq!(e.edit("moss", "mesh_per_m2", "54")?, r);
    assert!(!Recipe::load("off")?.enabled());
    assert_ne!(r.edit("", "seed", "4294967295")?.summary(), r.summary());
    Ok(())
}
#[test]
fn reject_unknown_duplicate_positional_and_excessive_controls() -> Result<()> {
    let r = Recipe::read(SAMPLE)?;
    for (name, bad) in [
        ("terrain_per_m2", "33"),
        ("mesh_per_m2", "-1"),
        ("wind", "1.01"),
        ("patch_m", "0"),
        ("wet_bias", "-1.1"),
        ("threshold", "1.01"),
        ("min_up", "-1"),
        ("height_m", "[0.6,0.3]"),
        ("colours", r##"["#QQQ000","#ffffff"]"##),
        ("wind_m", "1"),
    ] {
        assert!(r.edit("moss", name, bad).is_err(), "{name}");
    }
    for key in ["version", "hidden"] {
        let raw = r.text().replacen('{', &format!("{{\"{key}\":1,"), 1);
        assert!(Recipe::read(raw.as_bytes()).is_err());
    }
    let x = r.value();
    let positional = json!([x["version"], x["seed"], x["grass"], x["moss"]]);
    assert!(Recipe::read(&serde_json::to_vec(&positional)?).is_err());
    assert!(Recipe::read(&[0; BYTES + 1]).is_err());
    Ok(())
}
#[cfg(not(fir_creek_standalone))]
#[test]
fn exclusions_and_static_faces_are_collected_independently() -> Result<()> {
    use crate::{
        gpu::pages::Page,
        math::{X, Y, Z},
        mesh::{Mesh, TURF},
    };
    let mut m = Mesh::default();
    let mut bed = Bed::new([-64, 0], [0; 2]);
    bed.soil[0] = [255; 2];
    m.bed = Some(bed);
    let tri = [Y, Y + Z, Y + X];
    for kind in [TURF, TURF, TURF, 14., 0., 2.] {
        m.tri(tri, Y, 0xffffff, kind);
    }
    let pages = [Page::new(m)?];
    let mut faces = faces::Faces::default();
    let r = Recipe::read(SAMPLE)?;
    faces.gather(&pages, [0; 2], &r, false);
    assert_eq!((faces.data.len(), faces.rocks), (4, 2));
    assert_eq!(faces.origin, [-64, 0]);
    faces.gather(&pages, [0; 2], &Recipe::load("off")?, false);
    assert!(faces.data.is_empty());
    faces.gather(&pages, [80, 0], &r, false);
    assert!(faces.data.is_empty());
    Ok(())
}

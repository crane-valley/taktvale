use super::*;

#[test]
fn profile_is_bounded_and_does_not_silently_drop_an_edit() -> Result<()> {
    let w = Weather::read("breeze")?;
    let mut file = serde_json::to_value(w)?;
    assert_eq!(serde_json::from_value::<Weather>(file.clone())?, w);
    file["unknown"] = true.into();
    assert!(serde_json::from_value::<Weather>(file).is_err());
    for invalid in [
        Weather { version: 2, ..w },
        Weather {
            attack_gain: 2.1,
            ..w
        },
        Weather {
            velocity_xz: [14., 9.],
            ..w
        },
        Weather { gust_mps: -1., ..w },
        Weather {
            turbulence: f32::NAN,
            ..w
        },
    ] {
        assert!(invalid.validate().is_err());
    }
    Ok(())
}

#[test]
fn overlapping_cells_survive_a_signed_shift_and_a_seek() -> Result<()> {
    let mut air = Volume::default();
    let w = Weather::read("gale")?;
    let p = V(-0.4, 0.8, -23.9);
    assert!(air.refresh(w, 1., p, &[]));
    assert_eq!(air.data.len() * 4, 32768);
    let first = air.data.clone();
    let v = air.velocity(p);
    assert!(!air.refresh(w, 1.0001, p, &[]));
    assert!(air.refresh(w, 1., p + X * 2.5 - Y * 1.25, &[]));
    assert!((air.velocity(p) - v).length() < 0.00002);
    assert!(air.refresh(w, 7., p, &[]));
    assert_ne!(air.data, first);
    assert!(air.refresh(w, 1., p, &[]));
    assert_eq!(air.data, first);
    let w = Weather { seed: 1, ..w };
    assert!(air.refresh(w, 1., p, &[]));
    assert_ne!(air.data, first);
    Ok(())
}

#[test]
fn blades_and_expanding_fronts_stay_local_and_do_not_accumulate() -> Result<()> {
    let w = Weather::read("combat")?;
    let mut air = Volume::default();
    let p = V(0., 0., 0.);
    let wave = Gust::wave("ripple", p, 5., 1.75, 12.);
    let blade = Gust::jet("blade", p, X, 2., 10.);
    assert!(air.refresh(w, 1., p, &[]));
    assert!(!air.refresh(w, 2., p + X * 100., &[]));
    assert!(air.refresh(w, 2., p, &[wave]));
    assert_eq!(air.velocity(p), p);
    assert!(air.velocity(X * 5.).0 > 11.);
    assert!(air.velocity(-X * 5.).0 < -11.);
    assert_eq!(air.velocity(X * 8.), p);
    assert_eq!(air.velocity(X * 5. + Y * 3.), p);
    assert!(air.refresh(w, 2., p, &[wave, blade]));
    assert!((air.velocity(p) - X * 10.).length() < 0.07);
    assert!(!air.refresh(w, 2., p, &[wave, blade]));
    assert!(air.refresh(w, 2., p, &[blade; 12]));
    assert_eq!(air.velocity(p), X * 16.);
    assert!(air.refresh(
        w,
        2.,
        p,
        &[Gust {
            at: X * 18.75,
            ..blade
        }]
    ));
    assert_eq!(air.velocity(X * 40.), p);
    let mut m = crate::mesh::Mesh::default();
    m.gusts.push(blade);
    m.offset_actors(X * 3.);
    assert_eq!(
        m.gusts[0],
        Gust {
            at: X * 3.,
            ..blade
        }
    );
    let still = Weather::read("calm")?;
    assert!(air.refresh(still, 2., p, &[wave, blade]));
    assert!(air.data.iter().all(|v| *v == [0; 4]));
    assert!(!air.refresh(still, 3., p + Y, &[wave]));
    Ok(())
}

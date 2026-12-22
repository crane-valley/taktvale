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

#[test]
fn probe_keeps_neighboring_ticks_and_repeats_an_exact_seek() -> Result<()> {
    let w = Weather::read("gale")?;
    let focus = V(-2.5, 1.4, 0.);
    let mut air = Volume::default();
    for t in [0, 120, 964, 1020, 36_000, 108_000, 1_000_000] {
        air.refresh(w, t as f32 / 60., focus, &[]);
        assert!(!air.refresh_tick(w, t, focus, &[]));
        assert_eq!(air.tick(), Some(i64::from(t)));
    }
    for t in [1_000_001, 16_777_216, 35_999_999] {
        assert!(air.refresh_tick(w, t, focus, &[]));
        let first = air.data.clone();
        assert!(air.refresh_tick(w, t + 1, focus, &[]));
        assert_eq!(air.tick(), Some(i64::from(t) + 1));
        assert_ne!(air.data, first);
        assert!(air.refresh_tick(w, t, focus, &[]));
        assert_eq!(air.data, first);
    }
    Ok(())
}

#[test]
fn world_cell_uses_floor_and_preserves_the_last_unit_on_each_axis() -> Result<()> {
    const LIMIT: i64 = 1 << 49;
    let mut air = Volume::default();
    let w = Weather::read("breeze")?;
    for q in [
        -LIMIT,
        -262145,
        -5121,
        -5120,
        -1,
        0,
        1,
        5119,
        5120,
        262144,
        LIMIT - 1,
    ] {
        let frame = WorldFocus::new([q; 3])?;
        air.refresh_world(w, 17, frame, &[]);
        let cell = air.record()["anchor_cell"].clone();
        for (i, offset) in frame.offset().array().into_iter().enumerate() {
            assert!((0.0..1.25).contains(&offset));
            assert_eq!(
                cell[i].as_i64().unwrap() * 5120 + (offset * 4096.) as i64,
                q
            );
        }
    }
    for q in [-LIMIT - 1, LIMIT, i64::MIN, i64::MAX] {
        for i in 0..3 {
            let mut p = [0; 3];
            p[i] = q;
            assert!(WorldFocus::new(p).is_err());
        }
    }
    Ok(())
}

#[test]
fn world_weather_keeps_full_ticks_and_shared_voxels_after_a_rebase() -> Result<()> {
    let mut air = Volume::default();
    let w = Weather::read("gale")?;
    let far = (1_i64 << 49) - 1;
    let p = [far - 5120, -5121, -far];
    let a = WorldFocus::new(p)?;
    let b = WorldFocus::new(p.map(|q| q + 5120))?;
    let same_cell = WorldFocus::new([p[0] - 1, p[1], p[2]])?;
    for t in [u64::from(u32::MAX), 1_u64 << 53, u64::MAX - 1] {
        assert!(air.refresh_world(w, t, a, &[]));
        assert!(!air.refresh_world(w, t, same_cell, &[]));
        let first = air.data.clone();
        assert!(air.refresh_world(w, t, b, &[]));
        assert_ne!(air.data, first);
        let index = |x: usize, y: usize, z: usize| (z * LAYERS + y) * SIDE + x;
        for z in 1..SIDE {
            for y in 1..LAYERS {
                for x in 1..SIDE {
                    assert_eq!(first[index(x, y, z)], air.data[index(x - 1, y - 1, z - 1)]);
                }
            }
        }
        assert!(air.refresh_world(w, t + 1, a, &[]));
        assert_eq!(air.record()["tick"], (t + 1).to_string());
        assert_ne!(air.data, first);
        assert!(air.refresh_world(w, t, a, &[]));
        assert_eq!(air.data, first);
    }
    Ok(())
}

#[test]
fn world_and_local_cache_entries_stay_distinct_and_gusts_follow_the_anchor() -> Result<()> {
    let w = Weather::read("combat")?;
    let mut air = Volume::default();
    let tick = 91;
    let point = WorldFocus::new([-1, 0, 0])?;
    let at = point.offset();
    let wake = Gust::jet("blade", at, X, 2., 3.);
    assert!(air.refresh_tick(w, tick, at, &[wake]));
    let v = air.velocity(at);
    assert!(v.0 > 0.);
    assert!(air.refresh_world(w, u64::from(tick), point, &[wake]));
    assert_eq!(air.velocity(at), v);
    assert!(air.refresh_world(w, u64::from(tick), point, &[]));
    assert_eq!(air.velocity(at), V::default());
    assert!(!air.refresh_world(w, u64::MAX, point, &[]));
    assert_eq!(air.record()["tick"], "0");
    Ok(())
}

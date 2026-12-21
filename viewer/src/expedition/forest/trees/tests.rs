use super::*;
use skeleton::{Crown, SLOTS};
#[test]
fn one_cut_preserves_unrelated_branches_and_undo_is_exact() -> Result<()> {
    let p = Profile::read(SOURCE)?;
    assert_eq!(p.text().as_bytes(), SOURCE);
    let q = p.prune("maple", [2, 1], true)?;
    assert_eq!(p.diff(&q)["changes"].as_array().unwrap().len(), 1);
    for v in 0..2 {
        let mut a = Crown::new(&p.maple, Form::Maple, v);
        a.limbs.retain(|b| b.address != [2, 1]);
        assert_eq!(a.limbs, Crown::new(&q.maple, Form::Maple, v).limbs);
    }
    assert!(q.prune("maple", [2, 1], true).is_err());
    assert_eq!(q.prune("maple", [2, 1], false)?.text(), p.text());
    assert!(p.prune("maple", [2, 1], false).is_err());
    Ok(())
}
#[test]
fn growth_edits_preserve_the_other_species_and_one_line_changes() -> Result<()> {
    let p = Profile::read(SOURCE)?;
    let q = p.edit("fir", "growth", "0.47")?;
    assert_eq!(
        q.text()
            .lines()
            .zip(p.text().lines())
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    assert_eq!(p.maple, q.maple);
    assert!(q.fir.scale() < p.fir.scale());
    let mut a = Noise::seed(44);
    let mut b = a.clone();
    plant(Form::Fir, Y, 3., [0.4, 0.8], &mut a);
    for _ in 0..3 {
        b.next();
    }
    assert_eq!(a.next(), b.next());
    Ok(())
}
#[test]
fn explicit_addresses_profiles_and_bounds_are_checked() -> Result<()> {
    let p = Profile::read(SOURCE)?;
    for (s, k, x) in [
        ("oak", "growth", "1"),
        ("fir", "wind", "2.01"),
        ("maple", "spokes", "9"),
        ("fir", "forks", "0"),
        ("maple", "pruned", "[[2,1],[2,1]]"),
        ("maple", "pruned", "[[7,0]]"),
        ("maple", "first_branch", "-0.1"),
        ("fir", "leaf_scale", "999"),
        ("maple", "wood", r##""#124""##),
        ("maple", "wind_m", "1"),
        ("fir", "growth", "0"),
    ] {
        assert!(p.edit(s, k, x).is_err(), "{k}");
    }
    let dupe = p.text().replacen('{', "{\"version\":1,", 1);
    assert!(Profile::read(dupe.as_bytes()).is_err());
    assert!(Profile::read(&[0; MAX + 1]).is_err());
    Ok(())
}
#[test]
fn every_detail_uses_the_same_pivots_and_tree_materials() -> Result<()> {
    let p = Profile::read(SOURCE)?;
    let lib = p.check_budget()?;
    let mut all = std::collections::BTreeSet::<usize>::new();
    for group in [0, 1, super::super::VARIANT, super::super::VARIANT + 1] {
        let mut ids = None;
        for level in 0..3 {
            let range = &lib.spans[group * 3 + level];
            let mut seen = std::collections::BTreeSet::new();
            for v in lib.data[range.start as usize * 40..range.end as usize * 40]
                .as_chunks::<40>()
                .0
            {
                let kind = f32::from_ne_bytes(v[36..].try_into()?);
                let slot = (kind.fract() * SLOTS as f32) as usize;
                assert!(matches!(kind.floor() as u8, 7 | 11 | 12 | 40..=55));
                assert!(slot > 0 && slot < lib.joints.len());
                seen.insert(slot);
            }
            if let Some(near) = &ids {
                assert_eq!(near, &seen)
            }
            all.extend(seen.iter().copied());
            ids = Some(seen);
        }
    }
    assert_eq!(all.len() + 1, lib.joints.len());
    Ok(())
}
#[test]
fn cohorts_share_stems_and_diverge_across_variants() -> Result<()> {
    let p = Profile::read(SOURCE)?;
    for f in [Form::Fir, Form::Maple] {
        let s = p.species(f);
        let a = Crown::new(s, f, 0);
        let b = Crown::new(s, f, 1);
        assert_ne!(a.limbs, b.limbs);
        for limb in a.limbs.iter().chain(&b.limbs) {
            assert!((limb.root - s.spine(limb.root.1)).length() < 1e-6);
            assert!((limb.tip - limb.root).length() > 0.02);
            for sprig in &limb.shoots {
                assert!((sprig.start - sprig.end).length() > 0.001);
            }
        }
    }
    Ok(())
}

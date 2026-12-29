use crate::{
    figures::{self, Figure},
    glb,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use taktvale_view::{
    gltf::{Model, Pose, Transform},
    math::V,
};

/// Read caller-supplied bytes only. Keep filenames and output policy in the consumer.
pub fn load(path: &std::path::Path) -> Result<Model> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take((64 << 20) + 1)
        .read_to_end(&mut bytes)?;
    Model::from_glb(&bytes)
}

pub fn inspect() -> Result<()> {
    let args = std::env::args_os().skip(2).collect::<Vec<_>>();
    ensure!(
        matches!(args.len(), 3 | 4),
        "inspect FILE.glb rest|CLIP SECONDS [NEW.png]"
    );
    let model = load(std::path::Path::new(&args[0]))?;
    let clip = match args[1].to_str() {
        Some("rest") => None,
        Some(id) => Some(id.parse()?),
        None => anyhow::bail!("invalid clip"),
    };
    let t = args[2].to_string_lossy().parse()?;
    let mut pose = Pose::default();
    model.sample(clip, t, Transform::default(), &mut pose)?;
    let joints: Vec<_> = model
        .joint_names()
        .zip(pose.joints())
        .map(|(name, joint)| json!({"name":name,"origin":joint.origin().array()}))
        .collect();
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut triangles = 0;
    for part in pose.parts() {
        triangles += part.vertices.len() / 120;
        for bytes in part.vertices.as_chunks::<40>().0 {
            let data = bytes.as_chunks::<4>().0;
            for i in 0..3 {
                let v = f32::from_le_bytes(data[i]);
                min[i] = min[i].min(v);
                max[i] = max[i].max(v);
            }
        }
    }
    if args.len() == 4 {
        #[cfg(all(windows, target_arch = "x86_64"))]
        crate::frames::preview(&model, &pose, min, max, std::path::Path::new(&args[3]))?;
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        anyhow::bail!("a preview needs Windows x64 with D3D12");
    }
    println!(
        "{}",
        json!({
            "clip":clip, "seconds":t, "joints":joints, "parts":pose.parts().len(),"triangles":triangles,
            "clips":model.clips().collect::<Vec<_>>(),
            "images":model.images().iter().map(|i|i.size).collect::<Vec<_>>(),
            "bounds":[min,max],"captured":args.len()==4,
        })
    );
    Ok(())
}

fn check_optional(
    base: &taktvale_pack::release::Catalog,
    bytes: &[u8],
    pin: taktvale_pack::Hash,
    base_policy: taktvale_pack::release::Policy,
) -> Result<()> {
    use std::io::Cursor;
    use taktvale_pack::{
        PAGE, hash,
        release::{AddonCatalog, AddonId, Policy, publish},
    };

    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    let policy = Policy {
        revision: 1,
        publisher: publish::public_key(&seed)?,
        ..base_policy
    };
    let publisher = publish::Publisher {
        policy,
        seed: &seed,
        content_key: Some(&key),
    };
    let mut sealed = Cursor::new(Vec::new());
    let number = 3u32.try_into()?;
    let id = AddonId::Expansion(number);
    let group = publisher.seal_addon_group(id, 5, Cursor::new(bytes), pin, &mut sealed)?;
    let notices = hash(b"additional notices");
    let catalog = publisher.sign_addon(base, id, 2..=3, notices, &[group])?;
    drop(seed);

    ensure!(AddonCatalog::open(&catalog, base, policy, AddonId::Language(number)).is_err());
    let extra = AddonCatalog::open(&catalog, base, policy, id)?;
    ensure!(extra.notices() == notices && extra.revision() == 1);
    let mut data = extra.open_group(5, sealed, Some(&key))?;
    drop(key);
    ensure!(data.is_paged() && data.window(3, 1, 1, PAGE)?.bytes() == [2]);
    data.verify()
}

pub fn pair() -> Result<[(Figure, Model); 2]> {
    use taktvale_pack::{Pack, Product, build, hash};
    let fish = figures::fish();
    let lamp = figures::lamp();
    let data = [
        glb::build(&fish)?.pack(),
        glb::build(&lamp)?.pack(),
        vec![1, 2],
    ];
    let inputs = data
        .iter()
        .enumerate()
        .map(|(i, bytes)| build::Input {
            product: Product {
                id: i as u32 + 1,
                kind: if i < 2 { 1 } else { 2 },
                version: 1,
                bytes: bytes.len() as u64,
                digest: hash(bytes),
                replaceable: false,
            },
            dependencies: if i < 2 { Vec::new() } else { vec![2, 1] },
        })
        .collect::<Vec<_>>();
    let mut raw = Vec::new();
    let reference_pin = build::write(&mut raw, 1, &inputs, |p| {
        Ok(data[p.id as usize - 1].as_slice())
    })?;
    let mut bytes = Vec::new();
    let pin = build::try_write_paged(&mut bytes, 1, &inputs, |p| {
        Ok(data[p.id as usize - 1].as_slice())
    })?
    .context("expected compressible model data")?;
    ensure!(bytes.len() < raw.len());
    drop(data);
    use std::io::Cursor;
    use taktvale_pack::release::{Catalog, Policy, Protection, Release, publish};
    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    let policy = Policy {
        game: 1,
        target: 1,
        revision: 1,
        protection: Protection::Encrypted,
        publisher: publish::public_key(&seed)?,
        mod_publisher: None,
    };
    let mut sealed = Cursor::new(Vec::new());
    let mut publisher = publish::Publisher {
        policy,
        seed: &seed,
        content_key: Some(&key),
    };
    let mut standalone = Cursor::new(Vec::new());
    publisher.seal(Cursor::new(&bytes), pin, &mut standalone)?;
    Release::open(standalone, policy, Some(&key))?.verify()?;
    let group = publisher.seal_group(5, Cursor::new(&bytes), pin, &mut sealed)?;
    publisher.policy.revision += 1;
    let signed = publisher.sign_catalog(hash(b"player"), hash(b"notices"), &[group])?;
    let catalog = Catalog::open(&signed, publisher.policy)?;
    ensure!(catalog.groups() == [group] && group.sealed_revision() == 1);
    drop(seed);
    check_optional(&catalog, &bytes, pin, policy)?;
    let mut reference = Pack::open(Cursor::new(raw), reference_pin, 1)?;
    let compressed = catalog.open_group(5, sealed, Some(&key))?;
    ensure!(compressed.is_paged());
    let mut reader = compressed.worker(16 << 20)?;
    drop(key);
    reader.request(&[3])?;
    let expected = reference.load(&[3], 16 << 20)?;
    let batch = reader.wait()?;
    ensure!(
        expected.iter().eq(batch.iter()),
        "protected pack differs from the cooked inputs"
    );
    let products = batch.iter().collect::<Vec<_>>();
    let [(a, first), (b, second), (scene, ids)] = products.as_slice() else {
        anyhow::bail!("incomplete scene");
    };
    ensure!(
        (a.id, b.id, scene.id) == (1, 2, 3)
            && (a.kind, b.kind, scene.kind) == (1, 1, 2)
            && products.iter().all(|(p, _)| p.version == 1)
            && *ids == [1, 2],
        "invalid scene"
    );
    Ok([
        (fish, Model::from_glb(first)?),
        (lamp, Model::from_glb(second)?),
    ])
}

pub fn sample(f: &Figure, model: &Model, t: f32, out: &mut Pose) -> Result<()> {
    model.sample(
        Some(0),
        t,
        Transform {
            translation: f.offset.array(),
            ..Transform::default()
        },
        out,
    )
}

fn compare(f: &Figure, model: &Model, pose: &mut Pose) -> Result<()> {
    assert!(model.clips().eq([("motion", 2.)]));
    assert!(model.joint_names().eq(f.joints.iter().map(|j| j.name)));
    assert_eq!(model.images().len(), 1);
    assert_eq!(model.images()[0].size, figures::SIZE);
    assert_eq!(model.images()[0].rgba, f.pixels);
    let mut first = Vec::<u8>::new();
    for t in [0., 0.5, 1.5, 2., 5., 0.5] {
        sample(f, model, t, pose)?;
        assert_eq!(pose.joints().len(), f.joints.len());
        for (i, j) in f.joints.iter().enumerate() {
            for p in [V::default(), V(0.25, 0., 0.)] {
                let actual = pose.joints()[i].point(p);
                let expected = f.expected(i, j.pivot + p, t);
                ensure!(
                    (actual - expected).length() < 0.00001,
                    "{} at {t}s: {actual:?} vs {expected:?}",
                    j.name
                );
            }
        }
        assert_eq!(pose.parts().len(), 1);
        let part = pose.parts().next().unwrap();
        assert_eq!(part.factor, f.tint);
        assert_eq!((part.image, part.double_sided), (0, false));
        assert_eq!(part.vertices.len(), f.indices.len() * 40);
        for (bytes, &index) in part.vertices.as_chunks::<40>().0.iter().zip(&f.indices) {
            let v = &f.vertices[usize::from(index)];
            let word = |i: usize| f32::from_le_bytes(bytes.as_chunks::<4>().0[i]);
            let p = V(word(0), word(1), word(2));
            ensure!(
                (p - f.position(v, t)).length() < 0.00001,
                "incorrect skinned position at {t}s"
            );
            let n = V(word(3), word(4), word(5));
            ensure!(
                (n - f.normal(v, t)).length() < 0.00001 && [word(6), word(7)] == v.uv,
                "invalid normal or UV"
            );
        }
        if t == 0.5 {
            if first.is_empty() {
                first.extend(part.vertices);
            } else {
                assert!(first == part.vertices);
            }
        }
    }
    assert!(sample(f, model, f32::NAN, pose).is_err());
    assert!(pose.parts().next().is_none() && pose.joints().is_empty());
    Ok(())
}

fn malformed(f: &Figure) -> Result<usize> {
    let mut glb = glb::build(f)?;
    let valid = glb.pack();
    assert!(Model::from_glb(&valid[..valid.len() - 1]).is_err());
    let mut rejected = 1;
    for (path, wrong) in [
        ("/bufferViews/0/byteStride", json!(39)),
        ("/accessors/0/count", json!(u64::MAX)),
        ("/skins/0/joints/0", json!(1)),
        ("/nodes/2/children/0", json!(2)),
        ("/textures/0/source", json!(1)),
        ("/animations/0/channels/0/target/node", json!(2000)),
    ] {
        let original = glb.root.pointer_mut(path).unwrap().take();
        *glb.root.pointer_mut(path).unwrap() = wrong;
        ensure!(
            Model::from_glb(&glb.pack()).is_err(),
            "accepted corrupt {path}"
        );
        *glb.root.pointer_mut(path).unwrap() = original;
        rejected += 1;
    }
    let offset = |view: usize| {
        glb.root["bufferViews"][view]["byteOffset"]
            .as_u64()
            .unwrap() as usize
    };
    for (at, wrong) in [
        (32, &[255][..]),
        (36, &[0; 4]),
        (offset(1), &[255, 255]),
        (offset(2), &[0]),
        (offset(3) + 4, &[0; 4]),
    ] {
        let original = glb.bytes[at..at + wrong.len()].to_owned();
        glb.bytes[at..at + wrong.len()].copy_from_slice(wrong);
        ensure!(
            Model::from_glb(&glb.pack()).is_err(),
            "accepted corrupt byte at {at}"
        );
        glb.bytes[at..at + wrong.len()].copy_from_slice(&original);
        rejected += 1;
    }
    ensure!(glb.pack() == valid, "fixture changed");
    Ok(rejected)
}

pub fn check() -> Result<()> {
    let models = pair()?;
    let mut pose = Pose::default();
    for (f, model) in &models {
        compare(f, model, &mut pose)?;
    }
    let rejected = malformed(&models[0].0)?;
    println!("sampled {} rejected {rejected}", models.len());
    Ok(())
}

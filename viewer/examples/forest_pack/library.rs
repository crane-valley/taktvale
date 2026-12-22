use crate::{
    distant::{self, Crowns},
    gltf::Model,
    material::Skin,
    mesh::{self, Part},
    needles,
    sources::Sources,
    write::Writer,
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

const MODELS: [(&str, &str, usize); 19] = [
    ("fir_tree_01", "fir", 3),
    ("fir_sapling_medium", "young", 3),
    ("fir_sapling", "sapling", 3),
    ("tree_stump_01", "stump", 1),
    ("dead_tree_trunk", "log", 1),
    ("rock_moss_set_01", "boulder", 6),
    ("rock_moss_set_02", "stone", 7),
    ("fern_02", "fern", 4),
    ("pine_roots", "root", 2),
    ("dry_branches_medium_01", "twig", 3),
    ("moss_01", "moss", 12),
    ("grass_medium_01", "grass", 17),
    ("shrub_sorrel_01", "sorrel", 11),
    ("stone_fire_pit", "hearth", 1),
    ("hatchet", "axe", 1),
    ("folding_wooden_stool", "stool", 1),
    ("pot_enamel_01", "pot", 2),
    ("Lantern_01", "lantern", 2),
    ("root_cluster_01", "snag", 1),
];
fn textures(
    src: &Sources,
    out: &mut Writer,
    id: &str,
    name: &str,
) -> Result<BTreeMap<String, Skin>> {
    let mut skins = BTreeMap::new();
    let mut add = |asset: &str, stem: &str, label: &str, mask: bool| {
        let skin = Skin::read(src, asset, stem, mask, false)?;
        skin.write(out, label)?;
        skins.insert(label.to_string(), skin);
        Ok::<_, anyhow::Error>(())
    };
    match name {
        "fir" => {
            for (stem, key) in [
                ("bark", "bark"),
                ("trunk_a", "trunk-a"),
                ("trunk_b", "trunk-b"),
                ("twig", "sprays"),
            ] {
                add(id, stem, key, key == "sprays")?;
            }
            add("pine_bark", "", "pine", false)?;
        }
        "young" | "sapling" => {
            add(id, "branches", &format!("{name}-bark"), false)?;
            add(id, "twigs", &format!("{name}-twigs"), true)?;
        }
        "root" => {
            add(id, "a", "root-a", false)?;
            add(id, "b", "root-b", false)?;
        }
        "lantern" => add(id, "brass", name, false)?,
        _ => add(
            id,
            "",
            name,
            matches!(name, "grass" | "moss" | "sorrel" | "fern"),
        )?,
    }
    Ok(skins)
}

fn tree(
    src: &Model,
    name: &str,
    v: usize,
    skins: &BTreeMap<String, Skin>,
    crowns: Crowns,
    out: &mut Writer,
) -> Result<()> {
    let key = format!("{name}-{v}");
    let mut parts = vec![];
    let mut needles = None;
    let mut original = None;
    for p in src.parts(v)? {
        let m = src.material(p)?;
        let k = match m {
            "fir_tree_01_bark" | "fir_tree_01_dead_branches" => "bark".to_string(),
            "fir_tree_01_trunk_a" => "trunk-a".to_string(),
            "fir_tree_01_trunk_b" => "trunk-b".to_string(),
            "fir_tree_01_trunk_c" => "pine".to_string(),
            "fir_tree_01_twig" => "sprays".to_string(),
            other if other.ends_with("_twigs") => format!("{name}-twigs"),
            other if other.ends_with("_branches") || other.ends_with("_branches_dead") => {
                format!("{name}-bark")
            }
            _ => anyhow::bail!("Unknown tree material {m}"),
        };
        let part = src.decode(p, &k)?;
        if k == "sprays" || k.ends_with("-twigs") {
            needles = Some(needles::fit_sprays(&part, "sprays")?);
            if name != "fir" {
                original = Some(part);
            }
        } else {
            parts.push(part);
        }
    }
    let leaves = needles.context("Missing crown")?;
    let edge = match name {
        "fir" => 0.058,
        "young" => 0.025,
        _ => 0.01,
    };
    let mut reduced: Vec<_> = parts.iter().map(|p| p.cluster(edge)).collect();
    reduced.push(leaves.clone());
    parts.push(original.unwrap_or(leaves));
    mesh::save(out, &key, &parts)?;
    mesh::save(out, &key, &reduced)?;
    let far = format!("{name}-far-{v}");
    let (sheets, atlas) = distant::bake(&far, &reduced, skins, crowns);
    atlas.write(out, &far)?;
    // The reference changes only the last mesh page. All views retain the same atlas.
    if crowns == Crowns::Branches {
        mesh::save(out, &key, &reduced)
    } else {
        mesh::save(out, &key, &[sheets])
    }
}
fn static_model(src: &Model, name: &str, v: usize, out: &mut Writer) -> Result<()> {
    let key = format!("{name}-{v}");
    let mut parts = vec![];
    for p in src.parts(v)? {
        let id = match src.material(p)? {
            "pine_roots_a" => "root-a",
            "pine_roots_b" => "root-b",
            _ => name,
        };
        parts.push(src.decode(p, id)?);
    }
    mesh::save(out, &key, &parts)?;
    let Some(cells) = crate::archive::cluster_cells(name) else {
        return Ok(());
    };
    for step in cells {
        let level: Vec<Part> = parts.iter().map(|p| p.cluster(step)).collect();
        ensure!(
            level.iter().any(|p| !p.indices.is_empty()),
            "No LOD for {key}"
        );
        mesh::save(out, &key, &level)?;
    }
    Ok(())
}
pub fn bake(src: &Sources, out: &mut Writer, firs: Crowns) -> Result<()> {
    let mut sprays = None;
    for (id, name, count) in MODELS {
        eprintln!("Packing {id}");
        let gltf = Model::open(src, id, count)?;
        let mut skins = textures(src, out, id, name)?;
        if let Some(needles) = sprays.take() {
            skins.insert("sprays".to_string(), needles);
        }
        for v in 0..count {
            if matches!(name, "fir" | "young" | "sapling") {
                let crowns = if name == "fir" { firs } else { Crowns::Sheets };
                tree(&gltf, name, v, &skins, crowns, out)
                    .with_context(|| format!("Processing {name}-{v}"))?;
            } else {
                static_model(&gltf, name, v, out)
                    .with_context(|| format!("Processing {name}-{v}"))?;
            }
        }
        if matches!(name, "fir" | "young") {
            sprays = skins.remove("sprays");
        }
    }
    Ok(())
}

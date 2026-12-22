use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{env, ffi::OsStr, path::Path, process::ExitCode};
use taktvale_assets::{
    Graph, Identity, Store,
    cook::Recipe,
    impact,
    range::{self, Manifest},
};

fn utf8<'a>(value: &'a OsStr, label: &str) -> Result<&'a str> {
    value
        .to_str()
        .with_context(|| format!("{label} must be UTF-8"))
}

fn run(args: &[std::ffi::OsString]) -> Result<Value> {
    match args {
        [op, root, input] if op == "register" => {
            let (source, status) = Store::open(Path::new(root))?.register(Path::new(input))?;
            Ok(json!({"ok": true, "source": source, "status": status}))
        }
        [op, root, digest, bytes] if op == "verify" => {
            let source = Identity::new(
                utf8(digest, "digest")?.into(),
                utf8(bytes, "bytes")?.parse()?,
            )?;
            Store::open(Path::new(root))?.verify(&source)?;
            Ok(json!({"ok": true, "source": source, "status": "verified"}))
        }
        [op, directory] if op == "graph" => {
            let graph = Graph::open(Path::new(directory))?;
            Ok(json!({"ok": true, "ids": graph.ids().collect::<Vec<_>>()}))
        }
        [op, directory, id] if op == "space-info" => {
            Graph::open(Path::new(directory))?.inspect_space(utf8(id, "UUID")?, None)
        }
        [op, root, directory, id, x, y, z] if op == "space-probe" => {
            let units = |value: &OsStr| -> Result<i64> { Ok(utf8(value, "anchor")?.parse()?) };
            let anchor = [units(x)?, units(y)?, units(z)?];
            let graph = Graph::open(Path::new(directory))?;
            let store = Store::open(Path::new(root))?;
            graph.inspect_space(utf8(id, "UUID")?, Some((&store, anchor)))
        }
        [op, directory, id, recipe] if op == "cook-key" => {
            let graph = Graph::open(Path::new(directory))?;
            let root = utf8(id, "UUID")?;
            let recipe = Recipe::open(Path::new(recipe))?;
            let key = graph.cook_key(root, &recipe)?;
            Ok(json!({"ok":true,"root":root,"key":key.to_string(),"payloads_verified":false}))
        }
        [op, old_dir, old_plan, new_dir, new_plan] if op == "cook-impact" => {
            let old = Graph::open(Path::new(old_dir)).context("Old descriptions")?;
            let new = Graph::open(Path::new(new_dir)).context("New descriptions")?;
            impact::analyze(&old, Path::new(old_plan), &new, Path::new(new_plan))
        }
        [op, layout, source, root] if op == "index-ranges" => {
            let store = Store::open(Path::new(root))?;
            let (manifest, status) = range::index(Path::new(layout), Path::new(source), &store)?;
            Ok(
                json!({"ok": true, "source_full_verified": true, "manifest": manifest, "status": status}),
            )
        }
        [op, source, offset, bytes] if op == "hash-range" => {
            let range = range::hash(
                Path::new(source),
                utf8(offset, "offset")?.parse()?,
                utf8(bytes, "bytes")?.parse()?,
            )?;
            Ok(json!({"ok": true, "range": range}))
        }
        [op, manifest, digest, cache, ids @ ..] if op == "plan-ranges" => {
            let manifest = Manifest::open(Path::new(manifest), utf8(digest, "manifest digest")?)?;
            let cache = Store::open(Path::new(cache))?;
            let ids = ids
                .iter()
                .map(|id| utf8(id, "range ID"))
                .collect::<Result<Vec<_>>>()?;
            manifest.demand(&cache, &ids)
        }
        [op, manifest, digest, source, cache, id] if op == "fetch-range" => {
            let manifest = Manifest::open(Path::new(manifest), utf8(digest, "manifest digest")?)?;
            let cache = Store::open(Path::new(cache))?;
            let range = manifest.fetch(Path::new(source), &cache, utf8(id, "range ID")?)?;
            Ok(json!({"ok": true, "source_full_verified": false, "range": range}))
        }
        [op, root, cache, directory, id] if op == "materialize" => {
            let graph = Graph::open(Path::new(directory))?;
            let store = Store::open(Path::new(root))?;
            let cache = Store::open(Path::new(cache))?;
            let id = utf8(id, "UUID")?;
            Ok(json!({"ok": true, "root": id, "objects": graph.materialize(&store, &cache, id)?}))
        }
        _ => anyhow::bail!(concat!(
            "Expected register STORE INPUT | verify STORE DIGEST BYTES | graph DESCRIPTIONS | ",
            "space-info DESCRIPTIONS UUID | space-probe STORE DESCRIPTIONS UUID X Y Z | ",
            "cook-key DESCRIPTIONS UUID RECIPE | cook-impact OLD_DESCRIPTIONS OLD_PLAN NEW_DESCRIPTIONS NEW_PLAN | ",
            "materialize STORE CACHE DESCRIPTIONS UUID | index-ranges LAYOUT SOURCE STORE | ",
            "hash-range SOURCE OFFSET BYTES | plan-ranges MANIFEST MANIFEST_DIGEST CACHE ID... | ",
            "fetch-range MANIFEST MANIFEST_DIGEST SOURCE CACHE ID"
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let message: String = format!("{error:#}").chars().take(4096).collect();
            let cause: String = error.root_cause().to_string().chars().take(8192).collect();
            println!("{}", json!({"ok": false, "error": message, "cause": cause}));
            ExitCode::FAILURE
        }
    }
}

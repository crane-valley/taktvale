use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{env, ffi::OsStr, path::Path, process::ExitCode};
use taktvale_assets::{Graph, Identity, Store, cook::Recipe};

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
        [op, directory, id, recipe] if op == "cook-key" => {
            let graph = Graph::open(Path::new(directory))?;
            let root = utf8(id, "UUID")?;
            let recipe = Recipe::open(Path::new(recipe))?;
            let key = graph.cook_key(root, &recipe)?;
            Ok(json!({"ok":true,"root":root,"key":key.to_string(),"payloads_verified":false}))
        }
        [op, root, cache, directory, id] if op == "materialize" => {
            let graph = Graph::open(Path::new(directory))?;
            let store = Store::open(Path::new(root))?;
            let cache = Store::open(Path::new(cache))?;
            let id = utf8(id, "UUID")?;
            Ok(json!({"ok": true, "root": id, "objects": graph.materialize(&store, &cache, id)?}))
        }
        _ => anyhow::bail!(
            "Expected register STORE INPUT | verify STORE DIGEST BYTES | graph DESCRIPTIONS | cook-key DESCRIPTIONS UUID RECIPE | materialize STORE CACHE DESCRIPTIONS UUID"
        ),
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

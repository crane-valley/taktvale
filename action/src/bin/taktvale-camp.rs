//! Local settlement publisher. World directories are explicit host choices.
#[path = "camp/session.rs"]
mod session;
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::{self, Read},
    path::Path,
    process::ExitCode,
};
use taktvale_action::camp::brief::{Blocked, Extension};
use taktvale_action::camp::{Input, Key, MAX_BYTES, Map, Plan, SAMPLE, store::Store};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn read(reader: impl Read) -> Result<Vec<u8>> {
    let mut data = vec![];
    reader.take(MAX_BYTES as u64 + 1).read_to_end(&mut data)?;
    if data.len() > MAX_BYTES {
        return Err("Input limit exceeded".into());
    }
    Ok(data)
}
fn sample() -> Result<Plan> {
    Ok(Plan::read(SAMPLE.as_bytes())?)
}

fn upgrade(plan: Plan, new_dir: &str) -> Result<Value> {
    let mut store = Store::create(Path::new(new_dir), plan.map.clone())?;
    store.run_plan(&plan, plan.inputs.len())?;
    Ok(store.view())
}

#[derive(Debug)]
struct InvalidConstruction(Blocked);
impl std::fmt::Display for InvalidConstruction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("extension_blocked")
    }
}
impl std::error::Error for InvalidConstruction {}

fn extend(world: &str, file: &str, options: &[String]) -> Result<Value> {
    let output = match options {
        [] => None,
        [flag, id, folder] if flag == "--publish" => Some((id, Path::new(folder))),
        _ => return Err("Expected extend WORLD FILE [--publish PREVIEW_ID NEW_DIR]".into()),
    };
    let source = Extension::read(&read(File::open(file)?)?)?;
    let store = Store::open(Path::new(world))?;
    let branch = store
        .preview_extension(source)
        .map_err(InvalidConstruction)?;
    if let Some((id, folder)) = output {
        Ok(branch.publish(id, folder)?.view())
    } else {
        Ok(branch.report().clone())
    }
}

fn run(args: &[String]) -> Result<Value> {
    match args{
        [op,world,file,opts @ ..] if op=="extend"=>extend(world,file,opts),
        [op,rest @ ..] if op=="serve"=>session::serve(rest),
        [op,rest @ ..] if op=="join"=>session::join(rest),
        [op,rest @ ..] if op=="tour"=>session::tour(rest),
        [op,root,opts @ ..] if op=="create"=>{
            let map=match opts{
                []=>Map::read(&read(io::stdin().lock())?)?,
                _=>session::source(opts)?.map,
            };
            Ok(Store::create(Path::new(root),map)?.view())
        }
        [op,root] if op=="inspect"=>Ok(Store::open(Path::new(root))?.view()),
        [op,root,p,g,n] if op=="lookup"=>{
            let store=Store::open(Path::new(root))?;
            let key=Key(p.parse()?,g.parse()?,n.parse()?);
            if !Input::Ack(key).valid(){return Err("Invalid operation ID".into());}
            Ok(json!({"tip":store.tip(),"cursor":store.cursor(),"receipt":store.camp().lookup(key),"orders":store.camp().progress()}))
        }
        [op,root,tip] if op=="apply"=>{
            let input:Input=serde_json::from_slice(&read(io::stdin().lock())?)?;
            let mut store=Store::open(Path::new(root))?;
            let reply=store.step(tip,input)?;
            Ok(json!({"reply":reply,"current":store.view()}))
        }
        [op,root,tip,limit] if op=="notify"=>{
            let mut store=Store::open(Path::new(root))?;
            let count=store.notify(tip,limit.parse()?)?;
            Ok(json!({"acknowledgements":count,"current":store.view()}))
        }
        [op,root,stop,opts @ ..] if op=="run"=>{
            let plan=match opts{
                []=>Plan::read(&read(io::stdin().lock())?)?,
                [s] if s=="--sample"=>sample()?,
                _=>return Err("Expected run DIR STOP [--sample]".into()),
            };
            let mut store=Store::open(Path::new(root))?;
            store.run_plan(&plan,stop.parse()?)?;
            Ok(store.view())
        }
        [op,file,new_dir] if op=="upgrade"=>upgrade(Plan::read(&read(File::open(file)?)?)?,new_dir),
        [op,flag,_,new_dir] if op=="upgrade" && flag=="--brief"=>upgrade(session::source(&args[1..3])?,new_dir),
        [op,root,file] if op=="export"=>{
            let store=Store::open(Path::new(root))?;
            store.export(Path::new(file))?;
            Ok(store.view())
        }
        [op,file,root] if op=="import"=>Ok(Store::import(Path::new(file),Path::new(root))?.view()),
        _=>Err("Expected serve WORLD ADDRESS [--guided|--race] [--observe PORT] [--record NEW_PLAN [--from SOURCE]], join ADDRESS ROLE, tour ADDRESS COUNT SOURCE, create NEW_DIR [SOURCE], inspect DIR, lookup DIR PLAYER GENERATION NUMBER, apply DIR TIP, notify DIR TIP LIMIT, run DIR STOP [--sample], upgrade PLAN NEW_DIR, upgrade --brief FILE NEW_DIR, extend WORLD FILE [--publish PREVIEW_ID NEW_DIR], export DIR NEW_FILE or import FILE NEW_DIR".into()),
    }
}
fn main() -> ExitCode {
    let args: Result<Vec<_>> = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| "Invalid argument".into()))
        .collect();
    match args.and_then(|args| run(&args)) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            let mut response = json!({"error":err.to_string()});
            if let Some(e) = err.downcast_ref::<InvalidConstruction>() {
                response["problem"] = json!(e.0);
            }
            eprintln!("{response}");
            ExitCode::FAILURE
        }
    }
}

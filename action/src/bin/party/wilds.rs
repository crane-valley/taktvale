use super::{File, Path, Read, Result, Value};
use taktvale_action::wilds::{
    MAX_INPUT, Plan,
    sleep::{self, Operation},
};

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [file, op, rest @ ..] = args else {
        return Err("Expected wilds PLAN OPERATION".into());
    };
    let (dir,operation)=match (op.as_str(),rest){
        ("save",[stop,dir])=>(dir,Operation::Save(stop.parse()?)),
        ("advance",[tip,stop,dir])=>(dir,Operation::Advance{tip,stop:stop.parse()?}),
        ("inspect",[dir])=>(dir,Operation::Inspect),
        ("check",[dir])=>(dir,Operation::Check),
        ("region",[x,z,dir])=>(dir,Operation::Region([x.parse()?,z.parse()?])),
        _=>return Err("Use wilds PLAN save TICK NEW_DIR, advance TIP STOP DIR, inspect DIR, check DIR or region X Z DIR".into()),
    };
    let mut bytes = Vec::new();
    File::open(file)?
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(sleep::run(Plan::read(&bytes)?, Path::new(dir), operation)?)
}

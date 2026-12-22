//! Inspection and loopback playback of a four-seat crossing.
#[path = "lobby.rs"]
mod lobby;
#[path = "ownership.rs"]
mod ownership;

use super::{Path, Result, Value, json};
use std::{fs::File, io::Read};
use taktvale_action::crossing::{
    Host, MAX_BYTES, MAX_TAKE_BYTES, Mission, Record, Store, Take, compare,
};

fn load(path: &str) -> Result<Mission> {
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    Ok(Mission::read(&data)?)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [path, op, tail @ ..] = args else {
        return Err("Expected crossing PLAN OPERATION".into());
    };
    if op == "watch" {
        let [index, entity, metres, radius] = tail else {
            return Err(
                "Expected crossing DIR watch INDEX_SHA256 ENTITY VIEW_METRES RADIUS".into(),
            );
        };
        return Ok(taktvale_action::crossing::ownership::watch(
            Path::new(path),
            index,
            entity.parse()?,
            metres.parse()?,
            radius.parse()?,
        )?);
    }
    if op == "owners" {
        return ownership::run(path, tail);
    }
    if matches!(op.as_str(), "serve" | "join") {
        return lobby::run(path, op, tail);
    }
    if op == "playback" {
        let [role, boundary] = tail else {
            return Err("Expected crossing TAKE playback player|dedicated TICK".into());
        };
        let host = match role.as_str() {
            "player" => Host::Player,
            "dedicated" => Host::Dedicated,
            _ => return Err("Choose player or dedicated".into()),
        };
        let mut data = Vec::new();
        File::open(path)?
            .take(MAX_TAKE_BYTES as u64 + 1)
            .read_to_end(&mut data)?;
        let mut report = Take::read(&data)?.check_host(host, boundary.parse()?)?;
        report["role"] = json!(role);
        return Ok(report);
    }
    let mission = load(path)?;
    let finish = |mut r: Record<'_>| -> Result<Value> {
        r.advance_to(mission.ticks())?;
        Ok(r.summary())
    };
    match (op.as_str(),tail){
        ("run",[])=>finish(Record::new(&mission)?),
        ("trace",[first,count])=>{
            let first:u32=first.parse()?;
            let count:u32=count.parse()?;
            if !(1..=128).contains(&count) || first.checked_add(count).is_none_or(|end|end>mission.ticks()){
                return Err("Choose 1 to 128 turns inside the recording".into())
            }
            let mut r=Record::new(&mission)?;
            r.advance_to(first)?;
            let before=r.state();
            let mut rows=Vec::new();
            for _ in 0..count{rows.push(r.advance()?);}
            Ok(json!({"version":1,"before":before,"turns":rows,"after":r.summary()}))
        }
        ("save"|"advance",[stop,dir])=>Ok(Store::save(&mission,Path::new(dir),stop.parse()?,op=="save")?.summary()),
        ("resume",[dir])=>finish(Store::open(&mission,Path::new(dir))?),
        ("compare",[other])=>Ok(compare(&mission,&load(other)?)?),
        ("lab",[role, paths @ ..]) if paths.len()<=1 =>{
            let hosted=match role.as_str(){
                "player"=>true,"dedicated"=>false,_=>return Err("Choose player or dedicated".into())
            };
            let mut r=if let Some(dir)=paths.first(){
                Store::open(&mission,Path::new(dir))?
            }else{Record::new(&mission)?};
            let start=r.tick();
            let traffic=r.lab(hosted)?;
            Ok(json!({"version":1,"role":role,"start":start,"traffic":traffic,"replay":r.summary()}))
        }
        _=>Err("Expected crossing PLAN run | trace FIRST COUNT | save STOP NEW_DIR | advance STOP DIR | resume DIR | compare PLAN | lab player|dedicated [DIR], crossing TAKE playback player|dedicated TICK, crossing PLAN serve|join, or crossing PLAN_OR_TAKE owners CONFIG COMMAND".into()),
    }
}

//! Compile two editable plans to one independent village expedition.
use super::{Book, decode, files, game, identity, outline, setting, validate};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_action::camp::{Id, MAX_BYTES, STORAGE, brief::Brief, store::Store, weight};

pub(in crate::road) fn run(brief: &Path, args: &[String]) -> Result<Value> {
    const USAGE: &str = "Use road outfit BRIEF STOREHOUSE_NAME OUTLINE NEW_PORT [--scene FILE]";
    let [pier, route, out, opts @ ..] = args else {
        bail!(USAGE)
    };
    ensure!(
        ![pier, route, out]
            .iter()
            .any(|s| s.is_empty() || s.starts_with("--")),
        USAGE
    );
    let view = setting(match opts {
        [] => None,
        [flag, path] if flag == "--scene" => Some(path),
        _ => bail!(USAGE),
    })?;
    let village = Brief::read(&files::read(brief, MAX_BYTES)?)
        .map_err(anyhow::Error::msg)?
        .compose()
        .map_err(|issue| {
            crate::project::Problem(json!({"file":brief,"step":issue.step,"problem":issue}))
        })?;
    let storehouse = *village
        .names
        .get(pier)
        .context("Expected the name of a storehouse in the settlement brief")?;
    let data = files::read(Path::new(route), outline::MAX_OUTLINE)?;
    let (book, mut report) = survey(route, &data, &view)?;
    if report["ok"] != true {
        return Ok(report);
    }

    let dir = Path::new(out);
    fs::create_dir(dir).context("Choose a new port folder")?;
    let plan = village.plan;
    let mut origin = Store::create(&dir.join("Origin"), plan.map.clone())?;
    origin.run_plan(&plan, plan.inputs.len())?;
    let booked = origin
        .provision(&origin.tip(), storehouse, book)
        .map_err(anyhow::Error::msg)?;
    arrivals(&origin, storehouse, &booked, &mut report)?;
    report["settlement"]["name"] = json!(pier);
    if report["ok"] == true {
        let bytes = cook(&booked, &view, &mut report)?;
        origin.export(&dir.join("village.tvc"))?;
        write_game(dir, &bytes)?;
    }
    Ok(report)
}

pub(super) fn survey(route: &str, data: &[u8], view: &[u8]) -> Result<(Book, Value)> {
    let (book, report) = outline::review(data).map_err(|issue| {
        crate::project::Problem(json!({"file":route,"code":issue.code,"pointer":issue.field}))
    })?;
    validate(&book, crate::Scene::read(view)?)?;
    Ok((book, report))
}

// The route check counts just the cargo. Also account for what stayed at home.
pub(super) fn arrivals(
    origin: &Store,
    storehouse: Id,
    booked: &Book,
    report: &mut Value,
) -> Result<()> {
    let stock = origin
        .camp()
        .buildings()
        .iter()
        .find(|b| b.id == storehouse)
        .context("Missing the storehouse")?
        .stock;
    let sent = booked.definition().depot;
    let reserved =
        weight(stock) - u16::from(sent.timber) - u16::from(sent.stone) - u16::from(sent.berries);
    let mut fits = true;
    for path in report["paths"]
        .as_array_mut()
        .context("Expected guided routes")?
    {
        let mut count = u64::from(reserved);
        for key in ["timber", "stone", "berries"] {
            count += path["depot"][key]
                .as_u64()
                .context("Missing cargo amount")?;
        }
        path["arrival_items"] = json!(count);
        if count > u64::from(STORAGE) {
            path["issue"] = json!({"code":"storehouse_full","needed":count,"capacity":STORAGE});
            fits = false;
        }
    }
    report["ok"] = json!(fits);
    report["settlement"] = json!({"tip":origin.tip(),"storehouse":storehouse,
        "stock":stock,"capacity":STORAGE,"inputs":origin.cursor()});
    report["source_campaign"] = report["campaign"].take();
    report["campaign"] = json!(booked.id());
    // The initial head belongs to the provisioned campaign too.
    report["head"] = super::super::Progress::new(booked).status()["head"].take();
    Ok(())
}

pub(super) fn cook(booked: &Book, view: &[u8], report: &mut Value) -> Result<Vec<u8>> {
    let bytes = game::cook(booked, view).map_err(anyhow::Error::msg)?;
    let id = identity(&bytes);
    let product = decode(&bytes, &id)?;
    ensure!(
        product.book.id() == booked.id(),
        "Round trip changed the booking"
    );
    report["game"] = product.info;
    Ok(bytes)
}

pub(super) fn write_game(dir: &Path, bytes: &[u8]) -> Result<()> {
    files::write(dir, "game.tvg", bytes)?;
    files::write(dir, "game.id", identity(bytes).as_bytes())?;
    Ok(())
}

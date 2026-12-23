//! Rehearse return cargo and an optional building project against a saved settlement.
use super::{Book, files, identity, outfit, outline, setting};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_action::{
    camp::{ITEMS, Id, MAX_BYTES, brief::Extension, store::Store},
    frontier::campaign::Progress,
};

const USAGE: &str = "Use road refit WORLD STOREHOUSE_ID OUTLINE [--scene FILE] [--goal EXTENSION] [--publish PREVIEW_ID NEW_PORT | --depart NEW_PORT]";

pub(in crate::road) fn run(world: &Path, args: &[String]) -> Result<Value> {
    let [pier, route, rest @ ..] = args else {
        bail!(USAGE)
    };
    let pier: Id = pier.parse().context(USAGE)?;
    let (scene, rest) = option("--scene", rest);
    let (goal, rest) = option("--goal", rest);
    let publish = match rest {
        [] => None,
        [flag, expected, folder] if flag == "--publish" => {
            Some((Some(expected), Path::new(folder)))
        }
        [flag, folder] if flag == "--depart" => Some((None, Path::new(folder))),
        _ => bail!(USAGE),
    };
    if let Some((_, dir)) = publish {
        ensure!(
            dir.file_name().is_some() && !dir.as_os_str().to_string_lossy().starts_with("--"),
            USAGE
        );
    }
    let view = setting(scene)?;
    let data = files::read(Path::new(route), outline::MAX_OUTLINE)?;
    let goal = goal
        .map(|path| files::read(Path::new(path), MAX_BYTES))
        .transpose()?;
    let plan = goal
        .as_deref()
        .map(Extension::read)
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let (book, mut report) = outfit::survey(route, &data, &view)?;
    if report["ok"] != true {
        return Ok(report);
    }
    let origin = Store::open(world).context("Close the village before refitting")?;
    let depot = book.definition().depot;
    let booked = match origin.provision(&origin.tip(), pier, book) {
        Ok(book) => book,
        Err(code) => {
            let mut issue = json!({"code":code,"storehouse":pier,"tip":origin.tip()});
            if code == "storehouse_shortage"
                && let Some(b) = origin.camp().buildings().iter().find(|b| b.id == pier)
            {
                let needs = [depot.timber, depot.stone, depot.berries, 0, 0];
                let missing =
                    std::array::from_fn::<_, 5, _>(|i| needs[i].saturating_sub(b.stock[i]));
                issue = json!({"code":code,"storehouse":pier,"tip":origin.tip(),"pointer":"/depot",
                    "items":ITEMS,"stock":b.stock,"needed":needs,"missing":missing});
            }
            report["ok"] = json!(false);
            report["issue"] = issue;
            return Ok(report);
        }
    };
    outfit::arrivals(&origin, pier, &booked, &mut report)?;
    if report["ok"] != true {
        return Ok(report);
    }
    if let Some(plan) = &plan {
        report["goal_blake3_256"] = json!(goal.as_deref().map(identity));
        check_goals(&origin, &booked, plan, &mut report)?;
        if report["ok"] != true {
            return Ok(report);
        }
    }
    let bytes = outfit::cook(&booked, &view, &mut report)?;
    let seed = origin.transfer()?;
    report["village_blake3_256"] = json!(identity(&seed));
    report["outline_blake3_256"] = json!(identity(&data));
    let preview = identity(&serde_json::to_vec(&("taktvale-refit-1", &report))?);
    if let Some((expected, dir)) = publish {
        if let Some(expected) = expected {
            ensure!(expected == &preview, "Stale refit preview");
        }
        origin
            .create_export_directory(dir)
            .context("Choose a new port outside the village")?;
        files::write(dir, "village.tvc", &seed)?;
        outfit::write_game(dir, &bytes)?;
    }
    report["preview_id"] = json!(preview);
    report["published"] = json!(publish.is_some());
    Ok(report)
}

fn option<'a>(name: &str, args: &'a [String]) -> (Option<&'a str>, &'a [String]) {
    match args {
        [flag, value, tail @ ..] if flag == name => (Some(value.as_str()), tail),
        _ => (None, args),
    }
}

fn check_goals(origin: &Store, book: &Book, plan: &Extension, report: &mut Value) -> Result<()> {
    let mut best: Option<(u64, String)> = None;
    let paths = report["paths"].as_array_mut().context("Missing routes")?;
    for path in paths {
        let names: Vec<String> = serde_json::from_value(path["path"].clone())?;
        let route = names.join(",");
        // The fast survey shares chapter results. The real claim also depends
        // on the route's exact commands, dispatch, anchors and history.
        let run = Progress::new(book)
            .rehearse(&route)
            .map_err(anyhow::Error::msg)?;
        ensure!(
            run.report["complete"] == true
                && run.report["depot"] == path["depot"]
                && run.report["world_tick"] == path["world_tick"],
            "Route rehearsal disagrees with the survey"
        );
        let delivery = origin
            .delivery(book, &run.progress.encode())
            .map_err(anyhow::Error::msg)?;
        path["arrival"] = delivery.report().clone();
        path["goal"] = match delivery.preview_extension(plan) {
            Ok(mut outcome) => {
                let tick = path["world_tick"]
                    .as_str()
                    .context("Missing arrival tick")?
                    .parse::<u64>()?;
                if best.as_ref().is_none_or(|(t, _)| tick < *t) {
                    best = Some((tick, route));
                }
                json!({"ok":true,"preview_id":outcome["preview_id"].take(),
                    "next_tip":outcome["next_tip"].take(),"buildings":outcome["after"]["buildings"].take(),
                    "inputs":outcome["inputs"].as_array().context("Missing building inputs")?.len()})
            }
            Err(problem) => json!({"ok":false,"problem":problem}),
        };
    }
    if let Some((_, route)) = best {
        report["recommended"] = json!(route);
    } else {
        report["issue"] = json!({"code":"no_guided_route_meets_goal"});
        report["ok"] = json!(false);
    }
    Ok(())
}

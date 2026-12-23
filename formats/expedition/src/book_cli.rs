use super::{MAX_BYTES, Mission, OsStr, Path, Result, Value, input, json, publish, trip};
mod freight;
use std::ffi::OsString;
use taktvale_action::frontier::campaign::{
    Book, MAX_MANIFEST, MAX_PROGRESS, MAX_PROJECT_BYTES, Manifest, Progress, outline,
};
use trip::book::{self, Loaded, MAX_BOOK, patch};

pub(super) fn schema() -> Value {
    json!({"format":book::FORMAT,"max_bytes":MAX_BOOK,"patch":patch::FORMAT,"max_atlas_bytes":super::atlas::MAX_PAGE,
    "game":{"format":trip::game::FORMAT,"max_bytes":trip::game::MAX_GAME,"max_scene_bytes":trip::game::MAX_SCENE},
    "source":["project_file","campaign_directory"],"operations":{
        "part":["game","game_id","book|scene","new_file"],
        "provision":["file","id","world","tip","storehouse","new_file"],
        "cargo":["provisioned_file","id","world","progress"],
        "deliver":["provisioned_file","id","world","progress","next_tip"],
        "outline":["[new_outline]"],"valley":["[new_outline]"],"compose":["outline","[new_project]"],"trial":["outline","new_product"],
        "hunt":["[new_outline]"],"cook":["source","new_file"],"check":["source","file","id","[route]"],
        "recook":["source","base","from","new_file"],
        "inspect":["file","id"],"survey":["file","id"],"export":["file","id","new_project"],
        "atlas":["file","id","route","new_html"],
        "atlas-check":["file","id","route","html"],
        "run":["file","id","route","[new_progress]"],
        "resume":["file","id","progress","route","new_progress"],
        "diff":["base","from","target","to","new_patch"],
        "apply":["base","from","patch","to","new_file"]
    }})
}

fn source(path: &OsStr) -> Result<Book> {
    let root = Path::new(path);
    if !root.is_dir() {
        return Book::read_project(&input(path, MAX_PROJECT_BYTES)?).map_err(|e| e.code);
    }
    let manifest = Manifest::read(&input(
        root.join("campaign.json").as_os_str(),
        MAX_MANIFEST,
    )?)?;
    let templates = manifest
        .files()
        .map(|name| Mission::read(&input(root.join(name).as_os_str(), MAX_BYTES)?))
        .collect::<Result<_>>()?;
    manifest.bind(templates)
}

fn id(arg: &OsStr) -> Result<&str> {
    arg.to_str().ok_or("invalid_id")
}

fn inspect(data: &[u8], loaded: &Loaded) -> Value {
    let list = &loaded.book.definition().chapters;
    let ranges: Vec<_> = loaded
        .ranges
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "row":i,"offset":r.offset,"bytes":r.size,"blake3_256":r.hash.to_hex().as_str()
            })
        })
        .collect();
    let chapters: Vec<_> = list
        .iter()
        .zip(&loaded.templates)
        .map(|(c, i)| {
            json!({
                "chapter":c.id,"title":c.title,"row":i,"next":c.next
            })
        })
        .collect();
    let mut summary = json!({"version":1,"format":book::FORMAT,"file_blake3_256":trip::identity(data),
        "campaign":loaded.book.id(),"title":loaded.book.definition().title,"bytes":data.len(),"chapters":chapters,"ranges":ranges});
    let m = loaded.book.definition();
    if let Some(home) = &m.outpost {
        summary["manifest_version"] = json!(m.version);
        summary["outpost"] = json!(home);
        summary["depot"] = json!(m.depot);
    }
    summary
}

fn route(
    book: &Book,
    prior: Option<&OsString>,
    path: &OsStr,
    new: Option<&OsString>,
) -> Result<(u8, Value)> {
    let progress = match prior {
        Some(src) => Progress::read(book, &input(src, MAX_PROGRESS)?)?,
        None => Progress::new(book),
    };
    let run = progress.rehearse(path.to_str().ok_or("expected_route")?)?;
    if run.report["ok"] != true {
        return Ok((3, run.report));
    }
    if let Some(file) = new {
        publish(file, &run.progress.encode())?;
    }
    Ok((0, run.report))
}

fn compare(author: &Book, loaded: &Book, plan: Option<&OsString>) -> Result<(u8, Value)> {
    use taktvale_action::frontier::crew::Recording;
    let same = author.id() == loaded.id();
    let mut value = json!({"version":1,"matches":same,"source":author.id(),"campaign":loaded.id()});
    if !same {
        return Ok((3, value));
    }
    if let Some(route) = plan {
        let route = route.to_str().ok_or("expected_route")?;
        let a = Progress::new(author).rehearse(route)?;
        let b = Progress::new(loaded).rehearse(route)?;
        if a.legs.len() != b.legs.len() {
            return Err("chapter_count");
        }
        let mut legs = Vec::new();
        for (left, right) in a.legs.into_iter().zip(b.legs) {
            if left.chapter != right.chapter || left.start != right.start {
                return Ok((
                    3,
                    json!({"version":1,"matches":false,"chapter":left.chapter,"field":"departure"}),
                ));
            }
            let mut leg = super::check::compare(
                &Recording::Placed(left.save),
                &Recording::Placed(right.save),
            )?;
            leg["chapter"] = json!(left.chapter);
            if leg["matches"] != true {
                return Ok((3, leg));
            }
            legs.push(leg);
        }
        if a.report != b.report || a.progress.encode() != b.progress.encode() {
            return Ok((3, json!({"version":1,"matches":false,"field":"progress"})));
        }
        value["outcome"] = a.report;
        value["legs"] = json!(legs);
    }
    Ok((0, value))
}

pub(super) fn execute(args: &[OsString]) -> Result<(u8, Value)> {
    let out = match args {
        [op] if op == "schema" => schema(),
        [op, src, digest, world, tip, warehouse, new] if op == "provision" => {
            freight::provision(src, digest, world, tip, warehouse, new)?
        }
        [op, src, digest, world, progress] if op == "cargo" => {
            freight::delivery(src, digest, world, progress, None)?
        }
        [op, src, digest, world, progress, next] if op == "deliver" => {
            freight::delivery(src, digest, world, progress, Some(next))?
        }
        [op, tail @ ..]
            if (op == "outline" || op == "valley" || op == "hunt") && tail.len() <= 1 =>
        {
            let guide = outline::guide()?;
            if let [new] = tail {
                publish(
                    new,
                    if op == "valley" {
                        outline::REEDGLASS
                    } else if op == "hunt" {
                        outline::LAST_BELL
                    } else {
                        outline::SAMPLE
                    },
                )?;
            }
            guide
        }
        [op, path, tail @ ..]
            if (op == "compose" && tail.len() <= 1) || (op == "trial" && tail.len() == 1) =>
        {
            let draft = input(path, outline::MAX_OUTLINE)?;
            let (source, mut report) = match outline::review(&draft) {
                Ok(run) => run,
                Err(e) => return Ok((2, json!({"version":1,"error":e.code,"field":e.field}))),
            };
            if op == "trial" {
                // A verified product can reproduce a loss in the atlas and player.
                // The editable project writer below still requires every path to win.
                let bytes = book::cook(&source)?;
                let id = trip::identity(&bytes);
                let loaded = book::open(&bytes, &id)?;
                if loaded.book.id() != source.id() {
                    return Err("campaign_mismatch");
                }
                report["file_blake3_256"] = json!(id);
                report["bytes"] = json!(bytes.len());
                report["format"] = json!(book::FORMAT);
                publish(&tail[0], &bytes)?;
                return Ok((if report["ok"] == true { 0 } else { 3 }, report));
            }
            if report["ok"] != true {
                return Ok((3, report));
            }
            if let [new] = tail {
                let bytes =
                    serde_json::to_vec_pretty(&source.project()).map_err(|_| "project_encode")?;
                if bytes.len() > MAX_PROJECT_BYTES {
                    return Err("input_limit");
                }
                publish(new, &bytes)?;
            }
            report
        }
        [op, path, new] if op == "cook" => {
            let bytes = book::cook(&source(path)?)?;
            let loaded = book::open(&bytes, &trip::identity(&bytes))?;
            let report = inspect(&bytes, &loaded);
            publish(new, &bytes)?;
            report
        }
        [op, path, base, from, new] if op == "recook" => {
            let built = book::recook(&source(path)?, &input(base, MAX_BOOK)?, id(from)?)?;
            let loaded = book::open(&built.bytes, &trip::identity(&built.bytes))?;
            let mut report = inspect(&built.bytes, &loaded);
            report["reused_rows"] = json!(built.reused);
            publish(new, &built.bytes)?;
            report
        }
        [op, path, digest, part, new] if op == "part" => {
            let bytes = input(path, trip::game::MAX_GAME)?;
            let expected = id(digest)?;
            let game = trip::game::open(&bytes, expected)?;
            let (payload, hash) = match part.to_str() {
                Some("book") => (game.product, game.product_id),
                Some("scene") => (game.scene, game.scene_id),
                _ => return Err("game_part"),
            };
            publish(new, payload)?;
            json!({"version":1,"format":trip::game::FORMAT,"game_blake3_256":expected,"campaign":game.book.id(),
                "part":part.to_str(),"bytes":payload.len(),"file_blake3_256":hash})
        }
        [op, path, digest] if op == "survey" => {
            let loaded = book::open(&input(path, MAX_BOOK)?, id(digest)?)?;
            let mut report = Progress::new(&loaded.book).check()?;
            report["title"] = json!(loaded.book.definition().title);
            return Ok((if report["ok"] == true { 0 } else { 3 }, report));
        }
        [op, path, digest, route, page] if op == "atlas" || op == "atlas-check" => {
            let expected = id(digest)?;
            let bytes = input(path, trip::game::MAX_GAME)?;
            let portable = bytes.starts_with(trip::game::FORMAT.as_bytes());
            let book = if portable {
                trip::game::open(&bytes, expected)?.book
            } else {
                book::open(&bytes, expected)?.book
            };
            let (body, mut report) = super::atlas::render(
                &book,
                expected,
                route.to_str().ok_or("expected_route")?,
                portable,
            )?;
            if op == "atlas-check" {
                let actual = input(page, super::atlas::MAX_PAGE)?;
                let matches = actual == body;
                report["matches"] = json!(matches);
                return Ok((if matches { 0 } else { 3 }, report));
            }
            publish(page, &body)?;
            return Ok((if report["ok"] == true { 0 } else { 3 }, report));
        }
        [op, path, digest] if op == "inspect" => {
            let bytes = input(path, MAX_BOOK)?;
            inspect(&bytes, &book::open(&bytes, id(digest)?)?)
        }
        [op, src, path, digest, tail @ ..] if op == "check" && tail.len() <= 1 => {
            let loaded = book::open(&input(path, MAX_BOOK)?, id(digest)?)?;
            return compare(&source(src)?, &loaded.book, tail.first());
        }
        [op, path, digest, new] if op == "export" => {
            let loaded = book::open(&input(path, MAX_BOOK)?, id(digest)?)?;
            let bytes = serde_json::to_vec(&loaded.book.project()).map_err(|_| "project_encode")?;
            if bytes.len() > MAX_PROJECT_BYTES {
                return Err("input_limit");
            }
            publish(new, &bytes)?;
            json!({"version":1,"campaign":loaded.book.id(),"bytes":bytes.len()})
        }
        [op, path, digest, plan, tail @ ..] if op == "run" && tail.len() <= 1 => {
            let loaded = book::open(&input(path, MAX_BOOK)?, id(digest)?)?;
            return route(&loaded.book, None, plan, tail.first());
        }
        [op, path, digest, prior, plan, new] if op == "resume" => {
            let loaded = book::open(&input(path, MAX_BOOK)?, id(digest)?)?;
            return route(&loaded.book, Some(prior), plan, Some(new));
        }
        [op, base, from, item, to, new] if op == "diff" || op == "apply" => {
            let before = input(base, MAX_BOOK)?;
            let (bytes, format) = if op == "diff" {
                (
                    patch::diff(&before, id(from)?, &input(item, MAX_BOOK)?, id(to)?)?,
                    patch::FORMAT,
                )
            } else {
                (
                    patch::apply(&before, id(from)?, &input(item, patch::MAX_PATCH)?, id(to)?)?,
                    book::FORMAT,
                )
            };
            publish(new, &bytes)?;
            json!({"version":1,"format":format,"bytes":bytes.len(),"file_blake3_256":trip::identity(&bytes)})
        }
        _ => return Err("usage"),
    };
    Ok((0, out))
}

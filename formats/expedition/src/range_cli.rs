use super::{File, OsStr, Result, Value, input, json, publish, trip};
use std::ffi::OsString;
use taktvale_action::camp;
use trip::{
    book, game, identity, plan,
    ranges::{self, Index, Input, Span},
};

pub(super) fn schema() -> Value {
    json!({
        "format":ranges::FORMAT,"max_index_bytes":ranges::MAX_INDEX,
        "max_input_page_bytes":ranges::MAX_PAGE,"plan":plan::FORMAT,
        "position_base":0,"operations":{
            "cook-plan":["plan_json","new_plan"],
            "run-plan":["plan","file_id"],
            "index":["product","file_id","new_index"],
            "input":["product","index","index_id","position"],
            "book":["game","index","index_id","new_book"],
            "scene":["game","index","index_id","expected_book_id","new_scene"]
        }
    })
}

fn id(s: &OsStr) -> Result<&str> {
    s.to_str().ok_or("invalid_id")
}

fn summary(index: &Index, span: Span) -> Value {
    json!({"version":1,"product":index.product_format(),
        "indexed_product_blake3_256":index.product_id().to_hex().as_str(),
        "whole_product_verified":false, "product_bytes":index.product_len(),
        "range":{"offset":span.offset(),"bytes":span.size(),
            "blake3_256":span.digest().to_hex().as_str()}})
}

fn file(path: &OsStr) -> Result<File> {
    File::open(path).map_err(|_| "input_open")
}

fn part(path: &OsStr, index: &Index, book_id: Option<&str>, new: &OsStr) -> Result<Value> {
    let span = match book_id {
        None => index.book()?,
        Some(common) => index.scene(common)?,
    };
    let mut scratch = vec![0; span.size()];
    let bytes = span.read(&mut file(path)?, &mut scratch)?;
    let mut result = summary(index, span);
    if let Some(common) = book_id {
        result["expected_book_blake3_256"] = json!(common);
        result["part"] = json!("opaque_scene");
    } else {
        let loaded = book::open(bytes, span.digest().to_hex().as_str())?;
        result["campaign"] = json!(loaded.book.id());
        result["part"] = json!("book");
    }
    result["file_blake3_256"] = json!(span.digest().to_hex().as_str());
    publish(new, bytes)?;
    Ok(result)
}

fn lookup(path: &OsStr, index: &Index, position: &OsStr) -> Result<Value> {
    let position = position
        .to_str()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("input_position")?;
    let page = index.page(position)?;
    let mut scratch = [0; ranges::MAX_PAGE];
    let inputs = page.read(&mut file(path)?, &mut scratch)?;
    let mut result = summary(index, page.span());
    result["position"] = json!(position);
    result["page"] = json!({"first":page.first(),"count":page.count()});
    result["input"] = match inputs.get(position)? {
        Input::Turn(commands) => json!(commands),
        Input::Operation(op) => json!(op),
    };
    Ok(result)
}

pub(super) fn execute(args: &[OsString]) -> Result<Value> {
    match args {
        [op, source, new] if op == "cook-plan" => {
            let source = camp::Plan::read(&input(source, camp::MAX_BYTES)?)?;
            let bytes = plan::cook(&source)?;
            publish(new, &bytes)?;
            Ok(
                json!({"version":1, "format":plan::FORMAT,"file_blake3_256":identity(&bytes),
                "bytes":bytes.len(),"operations":source.inputs.len()}),
            )
        }
        [op, path, expected] if op == "run-plan" => {
            let loaded = plan::open(&input(path, plan::MAX_PLAN)?, id(expected)?)?;
            Ok(
                json!({"version":1, "format":plan::FORMAT,"operations":loaded.plan.inputs.len(),
                "map":loaded.plan.map.digest(),"state":loaded.state,"trace":loaded.trace}),
            )
        }
        [op, path, expected, new] if op == "index" => {
            let product = input(path, game::MAX_GAME)?;
            let bytes = ranges::build(&product, id(expected)?)?;
            let digest = identity(&bytes);
            let index = Index::open(&bytes, &digest)?;
            publish(new, &bytes)?;
            Ok(
                json!({"version":1, "format":ranges::FORMAT, "index_blake3_256":digest,
                "bytes":bytes.len(),"product":index.product_format(),"inputs":index.count(),
                "product_blake3_256":index.product_id().to_hex().as_str(),"product_bytes":product.len()}),
            )
        }
        [op, path, directory, expected, rest @ ..]
            if op == "input" || op == "book" || op == "scene" =>
        {
            let bytes = input(directory, ranges::MAX_INDEX)?;
            let index = Index::open(&bytes, id(expected)?)?;
            match rest {
                [position] if op == "input" => lookup(path, &index, position),
                [new] if op == "book" => part(path, &index, None, new),
                [book_id, new] if op == "scene" => part(path, &index, Some(id(book_id)?), new),
                _ => Err("usage"),
            }
        }
        _ => Err("usage"),
    }
}

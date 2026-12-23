use super::{Book, MAX_PROGRESS, OsStr, Path, Result, Value, book, id, input, json, publish, trip};
use taktvale_action::camp::store::Store;

fn load<'a>(bytes: &'a [u8], digest: &OsStr) -> Result<(Book, Option<&'a [u8]>)> {
    let expected = id(digest)?;
    if bytes.starts_with(trip::game::FORMAT.as_bytes()) {
        let game = trip::game::open(bytes, expected)?;
        Ok((game.book, Some(game.scene)))
    } else {
        Ok((book::open(bytes, expected)?.book, None))
    }
}

pub(super) fn provision(
    src: &OsStr,
    digest: &OsStr,
    world: &OsStr,
    tip: &OsStr,
    warehouse: &OsStr,
    new: &OsStr,
) -> Result<Value> {
    let bytes = input(src, trip::game::MAX_GAME)?;
    let (original, scene) = load(&bytes, digest)?;
    let prior = original.id().to_owned();
    let tip = id(tip)?;
    let warehouse = warehouse
        .to_str()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("storehouse_required")?;
    let store = Store::open(Path::new(world)).map_err(|_| "settlement_open")?;
    let booked = store.provision(tip, warehouse, original)?;
    let (format, packed) = if let Some(scene) = scene {
        (trip::game::FORMAT, trip::game::cook(&booked, scene)?)
    } else {
        (book::FORMAT, book::cook(&booked)?)
    };
    publish(new, &packed)?;
    Ok(
        json!({"version":1,"format":format,"tip":tip,"storehouse":warehouse,
        "depot":booked.definition().depot,"original_campaign":prior,"campaign":booked.id(),
        "file_blake3_256":trip::identity(&packed),"bytes":packed.len()}),
    )
}

pub(super) fn delivery(
    src: &OsStr,
    digest: &OsStr,
    world: &OsStr,
    progress: &OsStr,
    expected: Option<&OsStr>,
) -> Result<Value> {
    let bytes = input(src, trip::game::MAX_GAME)?;
    let (book, _) = load(&bytes, digest)?;
    let saves = input(progress, MAX_PROGRESS)?;
    let mut store = Store::open(Path::new(world)).map_err(|_| "settlement_open")?;
    let shipment = store.delivery(&book, &saves)?;
    let mut report = shipment.report().clone();
    report["committed"] = json!(expected.is_some());
    if let Some(next) = expected {
        if id(next)? != report["next_tip"] {
            return Err("different_delivery");
        }
        store.deliver(shipment).map_err(|_| "reopen_settlement")?;
    }
    Ok(report)
}

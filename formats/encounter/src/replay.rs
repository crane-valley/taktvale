use serde_json::{Value, json};
use taktvale_action::hunt::{Hunt, Transcript};
use taktvale_encounter::Result;

pub fn run(mut game: Hunt) -> Result<Value> {
    let mut transcript = Transcript::new(&game);
    for _ in 0..game.script().ticks {
        let orders = game.scripted();
        let events = game.step(orders).map_err(|e| e.code())?;
        transcript.add(orders, game.state(), &events);
    }
    Ok(
        json!({"version":1,"encounter":game.script().digest(),"trace":transcript.digest(),
        "summary":transcript.summary(),"final":game.state()}),
    )
}

pub fn compare(mut source: Hunt, mut binary: Hunt) -> Result<Value> {
    if source.script() != binary.script() {
        return Err("source_mismatch");
    }
    if source.state() != binary.state() {
        return Err("initial_state");
    }
    let mut original = Transcript::new(&source);
    let mut cooked = Transcript::new(&binary);
    let mut probes = 0u64;
    for tick in 0..source.script().ticks {
        let a = source.scripted();
        let b = binary.scripted();
        let (events, left) = source.inspect(a).map_err(|e| e.code())?;
        let (other, right) = binary.inspect(b).map_err(|e| e.code())?;
        original.add(a, source.state(), &events);
        cooked.add(b, binary.state(), &other);
        let field = if a != b {
            "orders"
        } else if events != other {
            "events"
        } else if left != right {
            "contact_checks"
        } else if source.state() != binary.state() {
            "state"
        } else if original.fingerprint() != cooked.fingerprint() {
            "trace"
        } else {
            probes += left.len() as u64;
            continue;
        };
        return Ok(json!({"version":1,"matches":false,"input":tick,"field":field}));
    }
    Ok(
        json!({"version":1,"matches":true,"ticks":source.script().ticks,"checks":probes,
        "trace":cooked.digest(),"summary":cooked.summary(),"encounter":source.script().digest()}),
    )
}

pub fn record(game: Hunt, boundary: u32) -> Result<(Vec<u8>, Value)> {
    if boundary > game.script().ticks {
        return Err("invalid_boundary");
    }
    let mut tape = taktvale_action::party::Timeline::new(game.script().clone())
        .map_err(|_| "recording_header")?;
    while tape.boundary() < boundary {
        tape.commit(tape.hunt().scripted())
            .map_err(|_| "recording_step")?;
    }
    let mut bytes = Vec::new();
    tape.write(&mut bytes).map_err(|_| "recording_write")?;
    let report = json!({"version":1,"bytes":bytes.len(),"boundary":tape.boundary(),
        "complete":tape.complete(),"trace":tape.digest(),"summary":tape.summary(),
        "encounter":tape.hunt().script().digest()});
    Ok((bytes, report))
}

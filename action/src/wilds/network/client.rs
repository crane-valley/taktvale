use super::{
    FINISH, History, JOIN, LIMIT, START, connect, hello, invalid, next, receipt, valid_tip,
    write_before,
};
use crate::{
    party::{TIMEOUT, TURN_BUDGET, address, read_before, read_slice_before},
    wilds::{
        Plan,
        feed::{MAX_PACKET, Replica, View},
    },
};
use serde_json::{Value, json};
use std::{io, net::TcpStream, time::Instant};

pub struct Follow<'a> {
    pub port: u16,
    pub slot: u8,
    pub tip: &'a str,
    pub track: Option<u64>,
    pub forget_after: Option<u32>,
}

fn packet<'a>(stream: &mut TcpStream, buffer: &'a mut [u8], end: Instant) -> io::Result<&'a [u8]> {
    let n = usize::from(u16::from_le_bytes(read_before(stream, end)?));
    let bytes = buffer
        .get_mut(..n)
        .ok_or_else(|| invalid("Observer packet exceeds limit"))?;
    read_slice_before(stream, end, bytes)?;
    Ok(bytes)
}

fn subject(view: &View, id: u64) -> Value {
    let row = view.actors().iter().find(|a| a.body.id == id);
    let visible = row.map(
        |a| json!({"at":a.at,"kind":a.body.kind,"motion":a.body.motion,"heading":a.body.heading}),
    );
    json!({"tick":view.tick(),"visible":visible})
}

/// The client reconstructs each view from wire bytes. It never runs the
/// movement plan or opens the host's checkpoint.
pub fn follow(plan: Plan, config: Follow<'_>) -> io::Result<Value> {
    Ok(receive(plan, config, |_| {})?.report)
}

pub(super) struct Completed {
    pub report: Value,
    pub start: u32,
    pub stop: u32,
    pub tip: String,
    pub history: String,
}

pub(super) fn receive(
    plan: Plan,
    config: Follow<'_>,
    mut accept: impl FnMut(&[u8]),
) -> io::Result<Completed> {
    if !valid_tip(config.tip) || config.port == 0 || config.track == Some(0) {
        return Err(invalid(
            "Expected a saved wildlife tip, port and positive subject ID",
        ));
    }
    let limit = plan.ticks;
    let mut rx = Replica::from_plan(plan, config.slot).map_err(invalid)?;
    let mut socket = TcpStream::connect_timeout(&address(config.port).into(), TIMEOUT)?;
    connect(&socket)?;
    write_before(
        &mut socket,
        &hello(config.slot, rx.source(), config.tip),
        Instant::now() + TURN_BUDGET,
    )?;
    let welcome = read_before::<START>(&mut socket, Instant::now() + JOIN + TIMEOUT)?;
    let start = u32::from_le_bytes(welcome[4..8].try_into().unwrap());
    let stop = u32::from_le_bytes(welcome[8..].try_into().unwrap());
    if &welcome[..4] != b"RWL1"
        || !(1..=LIMIT).contains(&stop.saturating_sub(start))
        || stop > limit
    {
        return Err(invalid("Invalid observer interval"));
    }
    if let Some(t) = config.forget_after
        && (!(start..stop).contains(&t) || !(t - start).is_multiple_of(super::PERIOD))
    {
        return Err(invalid("Select a delivered boundary before the final view"));
    }
    let mut history = History::new();
    let mut samples = Vec::new();
    let mut buffer = vec![0; MAX_PACKET];
    let mut tick = start;
    loop {
        let end = Instant::now() + TIMEOUT;
        let bytes = packet(&mut socket, &mut buffer, end)?;
        let (frame, accepted) = match rx.apply(bytes) {
            Ok(frame) => {
                history.totals.packet(bytes.len(), frame.full);
                (frame, bytes)
            }
            Err("need_full") => {
                history.totals.packet(bytes.len(), false);
                history.totals.requests += 1;
                write_before(&mut socket, &receipt(tick, None), end)?;
                let repair = packet(&mut socket, &mut buffer, end)?;
                let frame = rx.apply(repair).map_err(invalid)?;
                if !frame.full {
                    return Err(invalid("Expected a full repair"));
                }
                history.totals.packet(repair.len(), true);
                (frame, repair)
            }
            Err(message) => return Err(invalid(message)),
        };
        let view = rx.view().unwrap();
        if view.tick() != tick {
            return Err(invalid("Unexpected observer tick"));
        }
        let sum = frame.checksum;
        write_before(&mut socket, &receipt(tick, Some(sum)), end)?;
        history.accept(view, sum);
        accept(accepted);
        if let Some(id) = config.track {
            samples.push(subject(view, id));
        }
        if tick == stop {
            break;
        }
        if config.forget_after == Some(tick) {
            rx.forget();
        }
        tick = next(tick, stop);
    }
    let done = read_before::<FINISH>(&mut socket, Instant::now() + TIMEOUT)?;
    let tip = std::str::from_utf8(&done[4..]).map_err(|_| invalid("Invalid commit tip"))?;
    if &done[..4] != b"RWC1" || !valid_tip(tip) || tip == config.tip {
        return Err(invalid("Missing published tip"));
    }
    history.totals.host_bytes += FINISH as u64;
    let digest = history.digest();
    Ok(Completed {
        start,
        stop,
        tip: tip.to_owned(),
        report: json!({
            "ok":true,"version":1,"slot":config.slot,"from":start,"stop":stop,"tip":tip,
            "history_sha256":digest,"traffic":history.totals,
            "final_actors":rx.view().unwrap().actors().len(),"subject":config.track,"samples":samples
        }),
        history: digest,
    })
}

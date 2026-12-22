//! Translate a room to an absolute spawn in 1/4096 m units, then verify the route.
//! From the action crate, pipe the output to `taktvale room3 run` or `room3 inspect`.
//!
//! ```sh
//! cargo run --locked --example place_room -- 4096000000 0 -4096000000 --sample
//! cargo run --locked --example place_room -- -1 0 1 < examples/lantern-tor.json
//! ```
use std::{
    env,
    error::Error,
    ffi::OsString,
    io::{self, Read, Write},
};
use taktvale_action::{
    room3::{MAX_BYTES, Reject, Room, SAMPLE},
    space3::Position,
};

fn place(args: &[OsString], input: impl Read) -> Result<Vec<u8>, Box<dyn Error>> {
    let [x, y, z, options @ ..] = args else {
        return Err("Expected X Y Z [--sample]".into());
    };
    let coordinate = |arg: &OsString| -> Result<i64, Box<dyn Error>> {
        Ok(arg.to_str().ok_or("Expected an integer")?.parse()?)
    };
    let spawn = Position::new([coordinate(x)?, coordinate(y)?, coordinate(z)?])
        .map_err(Reject::Geometry)?;
    let source = match options {
        [] => {
            let mut bytes = Vec::new();
            input.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
            Room::read(&bytes)?
        }
        [flag] if flag == "--sample" => Room::read(SAMPLE.as_bytes())?,
        _ => return Err("Expected X Y Z [--sample]".into()),
    };
    let room = source.relocated(spawn)?;
    // A route can walk beyond the world even when all static objects fit.
    let mut state = room.initial();
    for &input in room.inputs() {
        state = room.step(state, input)?.0;
    }
    let output = serde_json::to_vec(room.scene())?;
    if output.len() > MAX_BYTES {
        return Err("Translated scene exceeds the room byte limit".into());
    }
    Ok(output)
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let scene = place(&args, io::stdin().lock())?;
    io::stdout().lock().write_all(&scene)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::{room3::Leg, space3::LIMIT};

    #[test]
    fn sample_and_stdin_produce_the_same_replayable_scene() {
        let args = ["4096000000", "0", "-4096000000", "--sample"].map(OsString::from);
        let bytes = place(&args, io::empty()).unwrap();
        assert_eq!(place(&args[..3], SAMPLE.as_bytes()).unwrap(), bytes);
        let room = Room::read(&bytes).unwrap();
        assert_eq!(room.scene().spawn, [4_096_000_000, 0, -4_096_000_000]);
    }

    #[test]
    fn a_route_that_would_cross_the_limit_is_rejected_before_output() {
        let mut scene = Room::read(SAMPLE.as_bytes()).unwrap().scene().clone();
        scene.route = vec![Leg {
            ticks: 100,
            x: 0,
            z: 1,
            jump: false,
        }];
        let bytes = serde_json::to_vec(&scene).unwrap();
        let args = ["0".into(), "0".into(), (LIMIT - 25_000).to_string().into()];
        let error = place(&args, &bytes[..]).unwrap_err();
        assert_eq!(error.to_string(), "region_overflow");
    }

    #[test]
    fn invalid_arguments_and_oversized_input_are_rejected() {
        let args = ["0", "0", "0", "--other"].map(OsString::from);
        assert!(place(&args, io::empty()).is_err());
        assert!(place(&args[..2], io::empty()).is_err());
        assert!(place(&args[..3], io::repeat(b' ')).is_err());
        let invalid = ["0", "0.5", "0", "--sample"].map(OsString::from);
        assert!(place(&invalid, io::empty()).is_err());
    }
}

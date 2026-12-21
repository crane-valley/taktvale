//! Offline CPU samples for the exact framing used by the loopback host.
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};
use taktvale_action::{
    Action, Arena, Command, Side,
    frontier::{Button as ActionButton, Input, crew},
    hunt::{Button, Command as Move, Orders},
    party,
    wire::{Request, Response},
};

const BATCH: u32 = 25_000;
const SAMPLES: usize = 51;

fn measure<T>(mut f: impl FnMut() -> T) -> Value {
    let mut samples = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES + 4 {
        let start = Instant::now();
        for _ in 0..BATCH {
            black_box(f());
        }
        if i >= 4 {
            samples.push(start.elapsed().as_nanos() as f64 / f64::from(BATCH));
        }
    }
    samples.sort_by(f64::total_cmp);
    json!({"median_ns":samples[SAMPLES/2],"p95_batch_ns":samples[(SAMPLES*95).div_ceil(100)-1]})
}

fn main() {
    let mut arena = Arena::default();
    let a = arena.spawn(0, Side::Player, 4, 4, 255).unwrap();
    let b = arena.spawn(1, Side::Player, 5, 4, 255).unwrap();
    arena.spawn(2, Side::Enemy, 4, 4, 255).unwrap();
    let accepted = vec![
        Command {
            actor: a,
            action: Action::Attack,
        },
        Command {
            actor: b,
            action: Action::Attack,
        },
    ];
    arena.step(&[]).unwrap();
    let events = arena.step(&accepted).unwrap().events;
    assert_eq!(events.len(), 2);
    let request = Request::Input {
        session: 1,
        sequence: 18737,
        target: 18740,
        action: Action::Attack,
    };
    let state = arena.save();
    let response = Response::Committed {
        session: 1,
        sequence: 18737,
        boundary: arena.tick(),
        state,
        accepted,
        events,
    };
    let mut x = vec![];
    let mut y = vec![];
    request.send(&mut x).unwrap();
    response.send(&mut y).unwrap();
    assert_eq!((x.len(), y.len()), (16, 189));
    let mut out = Vec::with_capacity(Response::MAX_ENCODED);
    let mut buf = [0; Response::MAX_ENCODED];
    assert_eq!(
        Request::decode(&x).unwrap().encode_into(&mut buf).unwrap(),
        x
    );
    assert_eq!(
        Response::decode(&y).unwrap().encode_into(&mut buf).unwrap(),
        y
    );
    let mut report = json!({"version":1,"target":env!("ACTION_TARGET"),"profile":env!("ACTION_PROFILE"),
        "source":env!("ACTION_SOURCE"),"batch":BATCH,"samples":SAMPLES,"input_bytes":x.len(),"commit_bytes":y.len()});
    report["send_input"] = measure(|| {
        out.clear();
        black_box(&request).send(black_box(&mut out)).unwrap();
        black_box(out.as_slice());
    });
    report["receive_input"] = measure(|| Request::receive(&mut black_box(x.as_slice())).unwrap());
    report["send_commit"] = measure(|| {
        out.clear();
        black_box(&response).send(black_box(&mut out)).unwrap();
        black_box(out.as_slice());
    });
    report["receive_commit"] = measure(|| Response::receive(&mut black_box(y.as_slice())).unwrap());
    report["encode_input"] = measure(|| {
        black_box(
            black_box(&request)
                .encode_into(black_box(&mut buf))
                .unwrap(),
        );
    });
    report["decode_input"] = measure(|| Request::decode(black_box(&x)).unwrap());
    report["encode_commit"] = measure(|| {
        black_box(
            black_box(&response)
                .encode_into(black_box(&mut buf))
                .unwrap(),
        );
    });
    report["decode_commit"] = measure(|| Response::decode(black_box(&y)).unwrap());
    report["save"] = measure(|| black_box(&arena).save());
    report["load"] = measure(|| Arena::load(black_box(&state)).unwrap());
    let input = Move {
        x: 1,
        z: -1,
        button: Button::Heavy,
    };
    let orders = Orders {
        online: [true, true, false, true],
        commands: [
            input,
            Move {
                x: -1,
                z: 1,
                button: Button::Wait,
            },
            Move::default(),
            Move {
                x: 0,
                z: -1,
                button: Button::Dodge,
            },
        ],
    };
    let turn = party::encode_turn(orders).unwrap();
    let packet = party::encode_input(1, 18740, input).unwrap();
    assert_eq!(party::decode_turn(turn).unwrap(), orders);
    assert_eq!(party::decode_input(packet, 1, 18740).unwrap(), input);
    report["party"] = json!({"input_bytes":packet.len(),"turn_bytes":turn.len(),
        "encode_input":measure(||party::encode_input(black_box(1),black_box(18740),black_box(input)).unwrap()),
        "decode_input":measure(||party::decode_input(black_box(packet),black_box(1),black_box(18740)).unwrap()),
        "encode_turn":measure(||party::encode_turn(black_box(orders)).unwrap()),
        "decode_turn":measure(||party::decode_turn(black_box(turn)).unwrap())});
    let stroke = Input {
        x: 1,
        z: -1,
        button: ActionButton::Heavy,
    };
    let choices = crew::Turn {
        commands: [
            stroke,
            Input {
                x: -1,
                z: 1,
                button: ActionButton::Use,
            },
            Input::default(),
            Input {
                x: 0,
                z: -1,
                button: ActionButton::Dodge,
            },
        ],
        players: 11,
    };
    let packed = choices.encode().unwrap();
    let input = crew::submission(1, 18740, stroke).unwrap();
    assert_eq!(crew::Turn::decode(packed).unwrap(), choices);
    assert_eq!(crew::admit(1, 18740, input).unwrap(), stroke);
    report["expedition"] = json!({"input_bytes":input.len(),"turn_bytes":packed.len(),
        "encode_input":measure(||crew::submission(black_box(1),black_box(18740),black_box(stroke)).unwrap()),
        "decode_input":measure(||crew::admit(black_box(1),black_box(18740),black_box(input)).unwrap()),
        "encode_turn":measure(||black_box(choices).encode().unwrap()),
        "decode_turn":measure(||crew::Turn::decode(black_box(packed)).unwrap())});
    println!("{report}");
}

//! Offline CPU samples for the exact framing used by the loopback host.
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};
use taktvale_action::{
    Action, Arena, Command, Side,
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
    println!("{report}");
}

//! Paired in-memory validation of a recording or a campaign.
use serde_json::json;
use std::{env, fs::File, hint::black_box, io::Read, time::Instant};
use taktvale_action::frontier::{crew::Recording, world::MAX_WORLD_SAVE};
use taktvale_expedition::{book, cook, identity, open};

fn time<T>(operation: impl FnOnce() -> T) -> u128 {
    let start = Instant::now();
    drop(black_box(operation()));
    start.elapsed().as_nanos()
}

fn pairs<A, B>(
    original: impl Fn() -> A + Copy,
    cooked: impl Fn() -> B + Copy,
) -> Vec<serde_json::Value> {
    let mut pairs = vec![];
    for i in 0..16 {
        let (json_ns, binary_ns) = if i % 2 == 0 {
            (time(original), time(cooked))
        } else {
            let bin = time(cooked);
            (time(original), bin)
        };
        pairs.push(json!({"json_first":i%2==0,"json_ns":json_ns,"binary_ns":binary_ns}));
    }
    pairs
}

fn campaign(file: std::ffi::OsString) -> Result<(), Box<dyn std::error::Error>> {
    use taktvale_action::frontier::campaign::{Book, MAX_PROJECT_BYTES};
    let mut raw = Vec::new();
    File::open(file)?
        .take(MAX_PROJECT_BYTES as u64 + 1)
        .read_to_end(&mut raw)?;
    let author = Book::read_project(&raw)?;
    let source = serde_json::to_vec(&author.project())?;
    let product = book::cook(&author)?;
    let id = identity(&product);
    let original = || Book::read_project(black_box(&source)).unwrap();
    let cooked = || {
        book::open(black_box(&product), black_box(&id))
            .unwrap()
            .book
    };
    assert_eq!(original().project(), cooked().project());
    let times = pairs(original, cooked);
    println!(
        "{}",
        json!({"version":1,"format":book::FORMAT,"file_blake3_256":id,
        "source_bytes":source.len(),"product_bytes":product.len(),
        "campaign":author.id(),"pairs":times})
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .ok_or("usage: load_cost SAVE.json | --book PROJECT.json")?;
    if path == "--book" {
        let project = args.next().ok_or("expected a campaign project")?;
        if args.next().is_some() {
            return Err("expected one campaign project".into());
        }
        return campaign(project);
    }
    if args.next().is_some() {
        return Err("usage: load_cost SAVE.json".into());
    }
    let mut source = Vec::new();
    File::open(path)?
        .take(MAX_WORLD_SAVE as u64 + 1)
        .read_to_end(&mut source)?;
    let record = Recording::read(&source)?;
    let product = cook(&record)?;
    let id = identity(&product);
    let original = || {
        let replay = Recording::read(black_box(&source)).unwrap();
        match &replay {
            Recording::Local(s) => {
                black_box(s.verify().unwrap());
            }
            Recording::Placed(w) => {
                black_box(w.verify().unwrap());
            }
        }
        replay
    };
    let cooked = || open(black_box(&product), black_box(&id)).unwrap().recording;
    let a = original();
    let b = cooked();
    assert_eq!(a, b);
    let pairs = pairs(original, cooked);
    println!(
        "{}",
        json!({"version":1,"file_blake3_256":id,"tick":record.local().tick,
        "source_bytes":source.len(),"product_bytes":product.len(),
        "json_lane_capacity":a.local().lanes.iter().map(String::capacity).sum::<usize>(),
        "binary_lane_capacity":b.local().lanes.iter().map(String::capacity).sum::<usize>(),
        "pairs":pairs})
    );
    Ok(())
}

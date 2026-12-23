//! In-memory startup cost for the same validated encounter.
use serde_json::json;
use std::{env, fs::File, hint::black_box, io::Read, time::Instant};
use taktvale_action::hunt::{Hunt, MAX_BYTES, SAMPLE, Script};
use taktvale_encounter::{cook, identity, open};

const PAIRS: usize = 21;
const LOADS: usize = 128;

fn batch<T>(mut operation: impl FnMut() -> T) -> u128 {
    let timer = Instant::now();
    for _ in 0..LOADS {
        drop(black_box(operation()));
    }
    timer.elapsed().as_nanos()
}

// Count owned capacity only. Exclude allocator metadata, decoder temporaries and other game fields.
fn retained(script: &Script) -> usize {
    fn bytes<T>(v: &Vec<T>) -> usize {
        v.capacity() * size_of::<T>()
    }
    let mut n = size_of::<Script>()
        + bytes(&script.boss.moves)
        + bytes(&script.weapons.light.path)
        + bytes(&script.weapons.heavy.path)
        + bytes(&script.overrides)
        + bytes(&script.offline);
    if let Some(plan) = &script.boss.phases {
        n += bytes(&plan.opening) + bytes(&plan.shifts);
        for shift in &plan.shifts {
            n += bytes(&shift.cycle);
        }
    }
    n
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let source = if let Some(path) = args.next() {
        if args.next().is_some() {
            return Err("usage: reader_cost [SCRIPT.json]".into());
        }
        let mut bytes = vec![];
        File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        bytes
    } else {
        SAMPLE.as_bytes().to_vec()
    };
    let product = cook(&source)?;
    let id = identity(&product)?;
    let json = || Hunt::read(black_box(&source)).unwrap();
    let binary = || open(black_box(&product), black_box(id)).unwrap();
    assert_eq!(json().script(), binary().script());
    assert_eq!(json().state(), binary().state());
    let mut previous = json().script().clone();
    previous.boss.approach = if previous.boss.approach == 600 {
        599
    } else {
        previous.boss.approach + 1
    };
    let prior = cook(&serde_json::to_vec(&previous)?)?;
    let prior_id = identity(&prior)?;
    let full = || cook(black_box(&source)).unwrap();
    let partial = || {
        taktvale_encounter::recook(black_box(&source), black_box(&prior), black_box(prior_id))
            .unwrap()
    };
    let delta = partial();
    assert_eq!(delta.encoded, [taktvale_encounter::Table::Encounter]);
    assert_eq!(product, delta.bytes);
    batch(full);
    batch(partial);
    batch(json);
    batch(binary);
    let mut pairs = Vec::new();
    for turn in 0..PAIRS {
        let (json_ns, binary_ns) = if turn % 2 == 0 {
            (batch(json), batch(binary))
        } else {
            let bin = batch(binary);
            (batch(json), bin)
        };
        let (cook_ns, recook_ns) = if turn % 2 == 0 {
            (batch(full), batch(partial))
        } else {
            let incremental = batch(partial);
            (batch(full), incremental)
        };
        pairs.push(json!({"json_first":turn%2==0,"json_ns":json_ns,"binary_ns":binary_ns,"cook_ns":cook_ns,"recook_ns":recook_ns}));
    }
    println!(
        "{}",
        json!({"version":1,"loads_per_batch":LOADS,"source_bytes":source.len(),
        "product_bytes":product.len(),"json_script_bytes":retained(json().script()),"binary_script_bytes":retained(binary().script()),"index_blake3_256":id.to_hex().as_str(),"batches":pairs})
    );
    Ok(())
}

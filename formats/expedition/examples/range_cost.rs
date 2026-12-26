//! Paired, warm one-input queries. Report observed times without a performance gate.
use std::{
    fs::File,
    hint::black_box,
    io::{Read, Seek, SeekFrom},
    time::Instant,
};
use taktvale_expedition::{
    self as trip, Result, plan,
    ranges::{self, Index, Input, MAX_INDEX, MAX_PAGE},
};

fn fetch<'a>(file: &mut File, buffer: &'a mut [u8]) -> Result<&'a [u8]> {
    if file.seek(SeekFrom::End(0)).map_err(|_| "seek")? != buffer.len() as u64 {
        return Err("length");
    }
    file.rewind().map_err(|_| "seek")?;
    file.read_exact(buffer).map_err(|_| "read")?;
    Ok(buffer)
}

fn full(product: &[u8], id: &str, at: u32) -> Result<Input> {
    if product.starts_with(plan::FORMAT.as_bytes()) {
        let input = plan::open(product, id)?
            .plan
            .inputs
            .get(at as usize)
            .copied()
            .ok_or("position")?;
        Ok(Input::Operation(input))
    } else {
        Ok(Input::Turn(
            trip::open(product, id)?.recording.local().at(at)?,
        ))
    }
}

fn batch(n: u32, mut lookup: impl FnMut() -> Result<Input>, expected: Input) -> Result<u128> {
    let start = Instant::now();
    for _ in 0..n {
        if black_box(lookup()?) != expected {
            return Err("different_input");
        }
    }
    Ok(start.elapsed().as_nanos() / u128::from(n))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [product, id, directory, pin, at] = args.as_slice() else {
        return Err("expected PRODUCT FILE_ID INDEX INDEX_ID POSITION");
    };
    let id = id.to_str().ok_or("id")?;
    let pin = pin.to_str().ok_or("pin")?;
    let at = at
        .to_str()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("position")?;
    let mut file = File::open(product).map_err(|_| "product")?;
    let mut side = File::open(directory).map_err(|_| "index")?;
    let mut d = Vec::new();
    Read::by_ref(&mut side)
        .take(MAX_INDEX as u64 + 1)
        .read_to_end(&mut d)
        .map_err(|_| "read")?;
    let index = Index::open(&d, pin)?;
    let span = index.page(at)?.span();
    let mut bytes = vec![0; index.product_len()];
    fetch(&mut file, &mut bytes)?;
    let expected = full(&bytes, id, at)?;
    if ranges::build(&bytes, id)? != d {
        return Err("different_directory");
    }
    let mut scratch = [0; MAX_PAGE];
    let mut directory_buffer = vec![0; d.len()];
    let mut all = vec![0; bytes.len()];
    let stages = [
        "file_full",
        "file_index_and_page",
        "file_page",
        "file_all_same_query",
        "memory_full",
        "memory_page",
        "decoded",
    ];
    let decoded = if index.product_format() == plan::FORMAT {
        plan::open(&bytes, id)?
            .plan
            .inputs
            .into_iter()
            .map(Input::Operation)
            .collect::<Vec<_>>()
    } else {
        let loaded = trip::open(&bytes, id)?;
        let save = loaded.recording.local();
        (0..save.tick)
            .map(|t| save.at(t).map(Input::Turn))
            .collect::<Result<Vec<_>>>()?
    };
    let repeats = if index.product_format() == plan::FORMAT {
        16
    } else {
        1
    };
    let mut times: [Vec<u128>; 7] = Default::default();
    println!(
        "format={} position={at} product={} index={} page={} expanded_input_array={}",
        index.product_format(),
        bytes.len(),
        d.len(),
        span.size(),
        std::mem::size_of_val(decoded.as_slice())
    );
    // Reverse order on every other round. Warm both directions before sampling.
    for round in 0..18 {
        let mut row = [0; 7];
        for step in 0..stages.len() {
            let i = if round % 2 == 0 {
                step
            } else {
                stages.len() - 1 - step
            };
            row[i] = match i {
                0 => batch(
                    repeats,
                    || full(fetch(&mut file, &mut all)?, id, at),
                    expected,
                )?,
                1 => batch(
                    128,
                    || {
                        Index::open(fetch(&mut side, &mut directory_buffer)?, pin)?
                            .page(at)?
                            .read(&mut file, &mut scratch)?
                            .get(at)
                    },
                    expected,
                )?,
                2 => batch(
                    128,
                    || index.page(at)?.read(&mut file, &mut scratch)?.get(at),
                    expected,
                )?,
                3 => batch(
                    128,
                    || index.page(at)?.view(fetch(&mut file, &mut all)?)?.get(at),
                    expected,
                )?,
                4 => batch(repeats, || full(black_box(&bytes), id, at), expected)?,
                5 => batch(
                    2048,
                    || index.page(black_box(at))?.view(&bytes)?.get(at),
                    expected,
                )?,
                _ => batch(65536, || Ok(decoded[black_box(at as usize)]), expected)?,
            };
        }
        if round >= 2 {
            for (list, n) in times.iter_mut().zip(row) {
                list.push(n);
            }
            println!("round={} ns={row:?}", round - 1);
        }
    }
    for (stage, mut list) in stages.into_iter().zip(times) {
        list.sort_unstable();
        println!("{stage} median_ns={}", (list[7] + list[8]) / 2);
    }
    Ok(())
}

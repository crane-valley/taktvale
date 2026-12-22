//! A bounded, single-threaded comparison using one fallback level per model.
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{env, hint::black_box, path::Path, time::Instant};
use taktvale_forest_compat::archive::{Pack, Page};
use taktvale_mesh_codec::{Decoder, Encoder};
use zstd_safe::{CCtx, DCtx};

const BLOCK: usize = 65536;
const RUNS: usize = 10;

struct Sample<'a> {
    page: &'a Page,
    raw: Vec<u8>,
    plain: Vec<Vec<u8>>,
    packed: Vec<u8>,
}

fn mesh<'a>(encoder: &'a mut Encoder, page: &Page, raw: &'a [u8]) -> Result<&'a [u8]> {
    Ok(encoder
        .encode(raw, page.groups.iter().map(|g| (g.vertices, g.indices)))?
        .unwrap_or(raw))
}

fn plain(ctx: &mut CCtx<'_>, dst: &mut [u8], src: &[u8]) -> Result<usize> {
    ctx.compress(dst, src, 3)
        .map_err(|e| anyhow::anyhow!("Encode: {}", zstd_safe::get_error_name(e)))
}

fn median(mut values: [u128; RUNS]) -> f64 {
    values.sort_unstable();
    (values[RUNS / 2 - 1] + values[RUNS / 2]) as f64 / 2_000_000.
}

// Keep OS cache state warm. Each call owns the same final allocation
// as a page delivered to the renderer, including both integrity checks.
fn read_cost(raw: &Pack, packed: &Pack) -> Result<serde_json::Value> {
    ensure!(
        raw.index.models.len() == packed.index.models.len(),
        "Different libraries"
    );
    let mut pairs = Vec::new();
    for (key, m) in &raw.index.models {
        let level = 1.min(m.levels.len() - 1);
        let a = &m.levels[level];
        let b = packed
            .index
            .models
            .get(key)
            .and_then(|m| m.levels.get(level))
            .context("Missing level")?;
        ensure!(
            a.decoded_digest.is_none()
                && a.decoded_bytes() == b.decoded_bytes()
                && a.decoded_digest() == b.decoded_digest(),
            "Expected matching levels and a raw source"
        );
        pairs.push([a, b]);
    }
    let mut times = [[0; RUNS]; 2];
    for round in 0..=RUNS {
        for i in 0..2 {
            let method = (round + i) % 2;
            let pack = [raw, packed][method];
            let start = Instant::now();
            for pair in &pairs {
                black_box(pack.geometry(pair[method])?);
            }
            if round > 0 {
                times[method][round - 1] = start.elapsed().as_nanos();
            }
        }
    }
    Ok(
        json!({"raw_ms":median(times[0]), "candidate_ms":median(times[1]),
        "directory": packed.digest, "compressed_pages":pairs.iter().filter(|p| p[1].decoded_digest.is_some()).count()}),
    )
}

fn main() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    ensure!(
        (1..=2).contains(&args.len()),
        "Expected a Fir Creek pack and optional compressed counterpart"
    );
    let pack = Pack::open(Path::new(&args[0]))?;
    let mut encoder = Encoder::new()?;
    let mut decoder = Decoder::new()?;
    let mut c = CCtx::try_create().context("Allocate compressor")?;
    let mut d = DCtx::try_create().context("Allocate decoder")?;
    let mut frame = vec![0; zstd_safe::compress_bound(BLOCK)];
    let mut output = Vec::new();
    let mut samples = Vec::new();
    let mut total = 0;
    for m in pack.index.models.values() {
        let page = &m.levels[1.min(m.levels.len() - 1)];
        total += page.decoded_bytes();
        ensure!(total <= 64 << 20, "Benchmark input exceeds 64 MiB");
        let raw = pack.geometry(page)?;
        output.resize(output.len().max(raw.len()), 0);
        let packed = mesh(&mut encoder, page, &raw)?.to_vec();
        let mut frames = Vec::new();
        for block in raw.chunks(BLOCK) {
            let len = plain(&mut c, &mut frame, block)?;
            frames.push(frame[..len].to_vec());
        }
        samples.push(Sample {
            page,
            raw,
            plain: frames,
            packed,
        });
    }

    let mut times = [[[0; RUNS]; 2]; 2];
    let mut bytes = [0; 2];
    // Untimed round trips first. Alternate the order of every timed pair.
    for round in 0..=RUNS {
        for i in 0..2 {
            let method = (round + i) % 2;
            let mut size = 0;
            let start = Instant::now();
            for s in &samples {
                if method == 0 {
                    for block in s.raw.chunks(BLOCK) {
                        let n = plain(&mut c, &mut frame, block)?;
                        size += black_box(&frame[..n]).len();
                    }
                } else {
                    size += black_box(mesh(&mut encoder, s.page, &s.raw)?).len();
                }
            }
            let encode = start.elapsed();
            let start = Instant::now();
            for s in &samples {
                let dst = &mut output[..s.raw.len()];
                if method == 0 {
                    for (block, frame) in dst.chunks_mut(BLOCK).zip(&s.plain) {
                        let n = d.decompress(&mut *block, frame).map_err(|e| {
                            anyhow::anyhow!("Decode: {}", zstd_safe::get_error_name(e))
                        })?;
                        ensure!(n == block.len(), "Short frame");
                    }
                } else {
                    dst[..s.packed.len()].copy_from_slice(&s.packed);
                    if s.packed.len() != dst.len() {
                        decoder.expand(dst, s.packed.len())?;
                    }
                }
                if round == 0 {
                    ensure!(dst == s.raw, "Geometry differs");
                }
                black_box(dst);
            }
            let decode = start.elapsed();
            if round > 0 {
                ensure!(size == bytes[method], "Encoded length changed");
                times[method][0][round - 1] = encode.as_nanos();
                times[method][1][round - 1] = decode.as_nanos();
            }
            bytes[method] = size;
        }
    }
    let stats = |i: usize| json!({"bytes": bytes[i], "encode_ms": median(times[i][0]), "decode_ms": median(times[i][1])});
    let mut report = json!({"directory":pack.digest, "pages":samples.len(), "raw_bytes":total, "runs":RUNS,
        "zstd_version":zstd_safe::version_number(), "zstd_frames":stats(0), "mesh_pages":stats(1)});
    if let Some(candidate) = args.get(1) {
        report["warm_reads"] = read_cost(&pack, &Pack::open(Path::new(candidate))?)?;
    }
    println!("{report}");
    Ok(())
}

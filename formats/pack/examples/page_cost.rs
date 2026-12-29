//! Small, reproducible in-memory comparison for the release format.
//! Run with --release. No network, disk cache or store traffic is timed.
use anyhow::{Context, Result, ensure};
use miniz_oxide::{
    deflate::core::{
        CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
    },
    inflate::{
        TINFLStatus,
        core::{
            DecompressorOxide, decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        },
    },
};
use std::{hint::black_box, time::Instant};
use taktvale_pack::PAGE;
use zstd_safe::{CCtx, DCtx};

#[derive(Clone, Copy)]
enum Method {
    Raw,
    Deflate,
    Standard,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Deflate => "deflate-1",
            Self::Standard => "zstd-1",
        }
    }
}

struct Trial {
    method: Method,
    encoder: CCtx<'static>,
    decoder: DCtx<'static>,
    deflater: CompressorOxide,
    inflater: DecompressorOxide,
    scratch: Vec<u8>,
}

impl Trial {
    fn new(method: Method) -> Result<Self> {
        Ok(Self {
            method,
            encoder: CCtx::try_create().context("encoder")?,
            decoder: DCtx::try_create().context("decoder")?,
            deflater: CompressorOxide::new(create_comp_flags_from_zip_params(1, 0, 0)),
            inflater: DecompressorOxide::default(),
            scratch: vec![0; 2 * PAGE],
        })
    }

    fn encode(&mut self, pages: &[&[u8]]) -> Result<Vec<Vec<u8>>> {
        let mut result = Vec::with_capacity(pages.len());
        for page in pages {
            let n = match self.method {
                Method::Raw => page.len(),
                Method::Deflate => {
                    self.deflater.reset();
                    let (status, used, written) = compress(
                        &mut self.deflater,
                        page,
                        &mut self.scratch,
                        TDEFLFlush::Finish,
                    );
                    ensure!(
                        status == TDEFLStatus::Done && used == page.len(),
                        "deflate encode"
                    );
                    written
                }
                Method::Standard => self
                    .encoder
                    .compress(&mut self.scratch[..], page, 1)
                    .map_err(|_| anyhow::anyhow!("encode"))?,
            };
            result.push(if n < page.len() {
                self.scratch[..n].to_vec()
            } else {
                page.to_vec()
            });
        }
        Ok(result)
    }

    fn decode(&mut self, raw: &[u8], frame: &[u8]) -> Result<()> {
        let dest = &mut self.scratch[..raw.len()];
        if frame.len() == raw.len() {
            dest.copy_from_slice(frame);
        } else {
            match self.method {
                Method::Raw => anyhow::bail!("short raw input"),
                Method::Deflate => {
                    self.inflater.init();
                    let (status, used, written) = decompress(
                        &mut self.inflater,
                        frame,
                        dest,
                        0,
                        TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
                    );
                    ensure!(
                        status == TINFLStatus::Done && used == frame.len() && written == raw.len(),
                        "deflate decode"
                    );
                }
                Method::Standard => {
                    let n = self
                        .decoder
                        .decompress(&mut dest[..], frame)
                        .map_err(|_| anyhow::anyhow!("decode"))?;
                    ensure!(n == raw.len());
                }
            }
        }
        ensure!(black_box(&*dest) == raw, "decode mismatch");
        Ok(())
    }
}

fn median(mut values: [u128; 7]) -> u128 {
    values.sort_unstable();
    values[3]
}

fn compare(name: &str, objects: &[&[u8]]) -> Result<()> {
    let pages: Vec<_> = objects.iter().flat_map(|data| data.chunks(PAGE)).collect();
    let middle = pages.len() / 2;
    let mut edit = pages[middle].to_vec();
    let at = edit.len() / 2;
    edit[at] ^= 1;
    let mut revised = pages.clone();
    revised[middle] = &edit;
    let methods = [Method::Raw, Method::Deflate, Method::Standard];
    let mut trials: Vec<_> = methods.into_iter().map(Trial::new).collect::<Result<_>>()?;
    let mut timings = [[[0; 7]; 3]; 3];
    // Rotate order and discard the first round for every method.
    for round in 0..8 {
        for offset in 0..trials.len() {
            let index = (round + offset) % trials.len();
            let trial = &mut trials[index];
            let start = Instant::now();
            let frames = trial.encode(&pages)?;
            let enc = start.elapsed().as_nanos();
            let start = Instant::now();
            for (raw, frame) in pages.iter().zip(&frames) {
                trial.decode(raw, frame)?;
            }
            let dec = start.elapsed().as_nanos();
            let start = Instant::now();
            trial.decode(pages[middle], &frames[middle])?;
            let one = start.elapsed().as_nanos();
            if round != 0 {
                for (i, t) in [enc, dec, one].into_iter().enumerate() {
                    timings[index][i][round - 1] = t;
                }
            }
        }
    }
    for (index, trial) in trials.iter_mut().enumerate() {
        let frames = trial.encode(&pages)?;
        let next = trial.encode(&revised)?;
        let different: Vec<_> = frames
            .iter()
            .zip(&next)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
        ensure!(different == [middle]);
        trial.decode(&edit, &next[middle])?;
        let payload: usize = frames.iter().map(Vec::len).sum();
        let [encode, decode, one] = timings[index].map(median);
        println!(
            "{name},{},{},{payload},{},{},{encode},{decode},{one}",
            trial.method.name(),
            pages.len(),
            frames[middle].len(),
            next[middle].len()
        );
    }
    Ok(())
}

fn layout(name: &str, objects: &[&[u8]]) -> Result<()> {
    use std::io::Cursor;
    use taktvale_pack::{Pack, Product, build, hash};

    let inputs: Vec<_> = objects
        .iter()
        .enumerate()
        .map(|(i, data)| build::Input {
            product: Product {
                id: i as u32 + 1,
                kind: 1,
                version: 1,
                digest: hash(data),
                bytes: data.len() as u64,
                replaceable: false,
            },
            dependencies: Vec::new(),
        })
        .collect();
    let raw = build::Layout::measure(&inputs)?.bytes();
    let source = |p: &Product| Ok(objects[p.id as usize - 1]);
    let mut bytes = Vec::new();
    let pin = if let Some(pin) = build::try_write_paged(&mut bytes, 1, &inputs, source)? {
        pin
    } else {
        bytes.clear();
        build::write(&mut bytes, 1, &inputs, source)?
    };
    let mut pack = Pack::open(Cursor::new(&bytes), pin, 1)?;
    pack.verify()?;
    let roots: Vec<_> = inputs.iter().map(|item| item.product.id).collect();
    let batch = pack.load(&roots, raw as usize)?;
    ensure!(
        batch
            .iter()
            .map(|(_, data)| data)
            .eq(objects.iter().copied())
    );
    let product = objects.len() / 2;
    let offset = objects[product].len() / 2;
    let one = pack.window(roots[product], offset as u64, 1, PAGE)?;
    ensure!(one.bytes() == [objects[product][offset]]);
    println!(
        "{name},{raw},{},{},{},{},{},{}",
        bytes.len(),
        pack.is_paged(),
        pack.index_bytes(),
        batch.plan().stored_bytes(),
        one.stored_bytes(),
        one.read_bytes()
    );
    Ok(())
}

fn main() -> Result<()> {
    let mission = include_bytes!("../../../action/examples/timber-crossing.json");
    let scene = include_bytes!("../../../viewer/timber-crossing/scene.json");
    let mut records = Vec::with_capacity(16 * PAGE);
    for i in 0..(16 * PAGE / 16) as u32 {
        for field in [i / 16, i % 64, (i / 128) % 256, 0] {
            records.extend_from_slice(&field.to_le_bytes());
        }
    }
    let mut noise = vec![0; records.len()];
    blake3::Hasher::new()
        .update(b"page comparison")
        .finalize_xof()
        .fill(&mut noise);
    if let Some(mode) = std::env::args().nth(1) {
        ensure!(
            mode == "--layout" && std::env::args().len() == 2,
            "expected [--layout]"
        );
        println!(
            "data,raw_bytes,file_bytes,paged,index_bytes,batch_stored,window_stored,window_decoded"
        );
        layout("crossing", &[mission, scene])?;
        layout("records", &[&records])?;
        layout("noise", &[&noise])?;
        return Ok(());
    }
    println!(
        "data,method,pages,payload_bytes,middle_bytes,replacement_bytes,encode_ns,decode_ns,middle_ns"
    );
    compare("crossing", &[mission, scene])?;
    compare("records", &[&records])?;
    compare("noise", &[&noise])?;
    Ok(())
}

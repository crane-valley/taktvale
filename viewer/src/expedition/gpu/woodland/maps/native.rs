use super::{Plan, check_bindings, layer_mips, material_plans};
use crate::forest_pack::Pack;
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

const PREFETCH_BYTES: u64 = 96 << 20;

/// Tightly packed texture planes, with layer-major, mip-minor ordering.
pub(in super::super) struct Material<'a> {
    pub key: &'a str,
    pub side: u32,
    pub mips: u32,
    pub layers: u32,
    pub planes: [&'a [u8]; 3],
    pub flags: [u8; 16],
}

enum Backing {
    Archive(Vec<u8>),
    Packed([Vec<u8>; 3]),
}

struct Prepared<'a> {
    plan: Plan<'a>,
    backing: Backing,
}

impl<'a> Prepared<'a> {
    fn new(plan: Plan<'a>) -> Result<Self> {
        let backing = if plan.layers() == 1 {
            let data = plan.pack.read(&plan.source.region)?;
            layer_mips(plan.source, plan.skip, &data, |_, _, _, _| {})?;
            Backing::Archive(data)
        } else {
            let bytes_per_plane = kept_plane(plan) * plan.names().len();
            let mut planes = std::array::from_fn(|_| Vec::with_capacity(bytes_per_plane));
            plan.visit_mips(|_, plane, _, _, pixels| planes[plane].extend_from_slice(pixels))?;
            Backing::Packed(planes)
        };
        Ok(Self { plan, backing })
    }

    fn material(&self) -> Material<'_> {
        let plan = self.plan;
        let planes = match &self.backing {
            Backing::Archive(data) => {
                let plane = plan.source.plane_bytes();
                borrowed_planes(data, plane, kept_plane(plan))
            }
            Backing::Packed(planes) => planes.each_ref().map(Vec::as_slice),
        };
        Material {
            key: plan.key,
            side: plan.side(),
            mips: plan.mips(),
            layers: plan.layers(),
            planes,
            flags: plan.flags(),
        }
    }
}

fn borrowed_planes(data: &[u8], plane: usize, kept: usize) -> [&[u8]; 3] {
    // The archive stores whole mip chains in plane order. Only the leading
    // mip in each verified chain can be skipped for the lean preset.
    [1, 2, 3].map(|i| &data[i * plane - kept..i * plane])
}

fn kept_plane(plan: Plan<'_>) -> usize {
    plan.source.plane_bytes() - (plan.skip * plan.source.size.pow(2)) as usize
}

fn peak_bytes(plan: Plan<'_>) -> u64 {
    let original = plan.source.region.length;
    if plan.layers() == 1 {
        original
    } else {
        // Repacking holds the destination planes and at most one raw layer.
        original + (3 * kept_plane(plan) * plan.names().len()) as u64
    }
}

const MAX_WORKERS: usize = 5;

#[derive(Clone, Copy)]
pub(in super::super) struct LoadStats {
    pub workers: usize,
    pub peak: u64,
}

pub(in super::super) fn materials(
    pack: &Pack,
    lean: bool,
    upload: impl FnMut(Material<'_>) -> Result<()>,
) -> Result<LoadStats> {
    let threads = thread::available_parallelism().map_or(1, usize::from);
    load(
        pack,
        lean,
        threads.saturating_sub(1).min(MAX_WORKERS),
        upload,
    )
}

fn load(
    pack: &Pack,
    lean: bool,
    workers: usize,
    mut upload: impl FnMut(Material<'_>) -> Result<()>,
) -> Result<LoadStats> {
    let plans = material_plans(pack, lean)?;
    let stats = prefetch(plans, workers, &mut upload)?;
    check_bindings(pack)?;
    Ok(stats)
}

fn fits(reserved: u64, bytes: u64) -> bool {
    // A single four-layer material can exceed the prefetch budget.
    // Process it alone, as in the sequential loader.
    reserved == 0 || bytes <= PREFETCH_BYTES.saturating_sub(reserved)
}

type Job<'a> = (Plan<'a>, mpsc::SyncSender<Result<Prepared<'a>>>);

fn prefetch<'a>(
    plans: impl Iterator<Item = Plan<'a>>,
    requested: usize,
    upload: &mut impl FnMut(Material<'_>) -> Result<()>,
) -> Result<LoadStats> {
    let (send, recv) = mpsc::sync_channel::<Job<'a>>(requested + 1);
    let waiting = Mutex::new(recv);
    let cancel = AtomicBool::new(false);
    thread::scope(|scope| {
        let mut pending = VecDeque::new();
        let result = (|| {
            let mut workers = 0;
            for i in 0..requested {
                let worker = thread::Builder::new()
                    .name(format!("fir-creek-material-{i}"))
                    .spawn_scoped(scope, || {
                        loop {
                            // Release the receiver lock before reading or hashing.
                            let job = waiting.lock().expect("Material workers").recv();
                            let Ok((plan, done)) = job else { break };
                            if cancel.load(Ordering::Acquire) {
                                break;
                            }
                            if done.send(Prepared::new(plan)).is_err() {
                                break;
                            }
                        }
                    });
                if worker.is_err() {
                    break;
                }
                workers += 1;
            }
            if workers == 0 {
                let mut peak = 0;
                for plan in plans {
                    peak = peak.max(peak_bytes(plan));
                    upload(Prepared::new(plan)?.material())?;
                }
                return Ok(LoadStats { workers, peak });
            }
            let mut plans = plans.peekable();
            let mut reserved = 0;
            let mut peak = 0;
            loop {
                while pending.len() < workers + 1 {
                    let Some(&next) = plans.peek() else { break };
                    let bytes = peak_bytes(next);
                    if !fits(reserved, bytes) {
                        break;
                    }
                    let (done, result) = mpsc::sync_channel(1);
                    send.send((plans.next().expect("Peeked material"), done))
                        .map_err(|_| anyhow::anyhow!("Material workers stopped"))?;
                    pending.push_back((bytes, result));
                    reserved += bytes;
                    peak = peak.max(reserved);
                }
                let Some((bytes, result)) = pending.pop_front() else {
                    break;
                };
                // Results and errors reach the GPU owner in original plan order.
                upload(
                    result
                        .recv()
                        .context("Material worker stopped")??
                        .material(),
                )?;
                reserved -= bytes;
            }
            debug_assert_eq!(reserved, 0);
            Ok(LoadStats { workers, peak })
        })();
        cancel.store(true, Ordering::Release);
        drop(pending);
        drop(send);
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;

    #[test]
    fn separate_chains_skip_their_own_top_mip() {
        let data = (0u8..240).collect::<Vec<_>>();
        let full = borrowed_planes(&data, 80, 80);
        assert_eq!(full, [&data[..80], &data[80..160], &data[160..]]);
        let lean = borrowed_planes(&data, 80, 16);
        assert_eq!(lean, [&data[64..80], &data[144..160], &data[224..]]);
        assert!(std::ptr::eq(lean[1].as_ptr(), data[144..].as_ptr()));
    }

    #[test]
    fn an_oversized_layer_loads_alone() {
        assert!(fits(0, PREFETCH_BYTES + 1));
        assert!(fits(PREFETCH_BYTES - 1, 1));
        assert!(!fits(1, PREFETCH_BYTES));
        assert!(!fits(PREFETCH_BYTES + 1, 1));
    }

    #[test]
    #[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK, CPU only"]
    fn compare_materials_to_the_reference_mip_walk() -> Result<()> {
        let path = std::env::var_os("TAKTVALE_TEST_FIR_CREEK_PACK")
            .map(PathBuf::from)
            .context("Missing TAKTVALE_TEST_FIR_CREEK_PACK")?;
        let pack = Pack::open(&path)?;
        for lean in [false, true] {
            let mut expected = Vec::new();
            for plan in material_plans(&pack, lean)? {
                let mut hashes = [Sha256::new(), Sha256::new(), Sha256::new()];
                plan.visit_mips(|_, i, _, _, pixels| hashes[i].update(pixels))?;
                expected.push((
                    plan.key.to_string(),
                    plan.side(),
                    plan.layers(),
                    plan.mips(),
                    plan.flags(),
                    hashes.map(|h| h.finalize()),
                ));
            }
            assert!(!expected.is_empty());
            let mut single = 0;
            for workers in [0, 1, MAX_WORKERS] {
                let mut actual = Vec::new();
                let report = load(&pack, lean, workers, |m| {
                    actual.push((
                        m.key.to_owned(),
                        m.side,
                        m.layers,
                        m.mips,
                        m.flags,
                        m.planes.map(Sha256::digest),
                    ));
                    Ok(())
                })?;
                assert_eq!(actual, expected);
                assert_eq!(report.workers, workers);
                if workers == 0 {
                    single = report.peak;
                }
                assert!(report.peak <= single.max(PREFETCH_BYTES));
            }
        }
        let mut calls = 0;
        let error = load(&pack, false, MAX_WORKERS, |_| {
            calls += 1;
            bail!("stop uploader")
        })
        .err()
        .context("Unexpected upload success")?;
        assert_eq!(calls, 1);
        assert_eq!(error.to_string(), "stop uploader");

        let mut invalid = Pack::open(&path)?;
        let keys = material_plans(&invalid, true)?
            .take(3)
            .map(|plan| plan.key.to_owned())
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), 3);
        let start = invalid.index.materials[&keys[1]].region.start;
        for key in &keys[1..] {
            invalid.index.materials.get_mut(key).unwrap().region.digest = "0".repeat(64);
        }
        for workers in [0, 1, MAX_WORKERS] {
            let mut uploaded = Vec::new();
            let error = load(&invalid, true, workers, |m| {
                uploaded.push(m.key.to_owned());
                Ok(())
            })
            .err()
            .context("Unexpected digest success")?;
            assert_eq!(uploaded, keys[..1]);
            assert_eq!(
                error.to_string(),
                format!("Pack data checksum mismatch at {start}")
            );
        }
        Ok(())
    }
}

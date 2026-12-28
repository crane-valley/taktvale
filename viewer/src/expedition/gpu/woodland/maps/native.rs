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
    fn new(plan: Plan<'a>, buffer: Vec<u8>) -> Result<Self> {
        let backing = if plan.layers() == 1 {
            let data = plan.pack.surface_into(plan.source, buffer)?;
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

const MAX_WORKERS: usize = 3;

// Only the uploader owns idle buffers. An issued job takes exclusive ownership
// until its verified planes have been copied to staging.
#[derive(Default)]
struct Buffers {
    idle: VecDeque<Vec<u8>>,
    retained: u64,
    reused: u64,
}

impl Buffers {
    fn take(&mut self, bytes: Option<u64>, reserved: u64) -> Vec<u8> {
        let mut data = Vec::new();
        if let Some(index) = self.idle.iter().position(|b| Some(b.len() as u64) == bytes) {
            data = self.idle.remove(index).expect("matching buffer");
            self.retained -= data.len() as u64;
            self.reused += data.len() as u64;
        }
        while self.retained > PREFETCH_BYTES.saturating_sub(reserved) {
            self.evict();
        }
        data
    }

    fn evict(&mut self) {
        self.retained -= self.idle.pop_front().expect("idle buffer").len() as u64;
    }

    fn release(&mut self, data: Vec<u8>) {
        if data.is_empty() || data.capacity() != data.len() || data.len() as u64 > PREFETCH_BYTES {
            return;
        }
        if self.idle.len() == MAX_WORKERS + 1 {
            self.evict();
        }
        self.retained += data.len() as u64;
        self.idle.push_back(data);
    }
}

#[derive(Clone, Copy)]
pub(in super::super) struct LoadStats {
    pub workers: usize,
    pub peak: u64,
    pub reused_archive_bytes: u64,
    pub early_ground: bool,
}

pub(in super::super) fn materials<T>(
    pack: &Pack,
    lean: bool,
    available: usize,
    open: impl FnOnce(usize) -> Result<T>,
    mut upload: impl FnMut(&mut T, Material<'_>) -> Result<()>,
) -> Result<(T, LoadStats)> {
    let plans = material_plans(pack, lean)?;
    let readers = available.min(MAX_WORKERS);
    let ready = prefetch(plans, readers, || open(available - readers), &mut upload)?;
    check_bindings(pack)?;
    Ok(ready)
}

fn fits(reserved: u64, bytes: u64) -> bool {
    // A single four-layer material can exceed the prefetch budget.
    // Process it alone, as in the sequential loader.
    reserved == 0 || bytes <= PREFETCH_BYTES.saturating_sub(reserved)
}

// The four ground layers share a repack. Oversized jobs still run alone
// at their directory position.
fn ahead<'a>(mut plans: impl Iterator<Item = Plan<'a>>) -> Option<Plan<'a>> {
    plans.find(|plan| plan.layers() > 1 && peak_bytes(*plan) <= PREFETCH_BYTES)
}

type Job<'a> = (Plan<'a>, Vec<u8>, mpsc::SyncSender<Result<Prepared<'a>>>);

fn prefetch<'a, T>(
    plans: impl Iterator<Item = Plan<'a>> + Clone,
    requested: usize,
    open: impl FnOnce() -> Result<T>,
    upload: &mut impl FnMut(&mut T, Material<'_>) -> Result<()>,
) -> Result<(T, LoadStats)> {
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
                            let Ok((plan, buffer, done)) = job else { break };
                            if cancel.load(Ordering::Acquire) {
                                break;
                            }
                            if done.send(Prepared::new(plan, buffer)).is_err() {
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
                let mut owner = open()?;
                let mut peak = 0;
                for plan in plans {
                    peak = peak.max(peak_bytes(plan));
                    upload(&mut owner, Prepared::new(plan, Vec::new())?.material())?;
                }
                return Ok((
                    owner,
                    LoadStats {
                        workers,
                        peak,
                        reused_archive_bytes: 0,
                        early_ground: false,
                    },
                ));
            }
            let mut buffers = Buffers::default();
            let issue = |plan: Plan<'a>, buffer| {
                let (done, result) = mpsc::sync_channel(1);
                send.send((plan, buffer, done))
                    .map_err(|_| anyhow::anyhow!("Material workers stopped"))?;
                Ok::<_, anyhow::Error>(result)
            };
            let priority = ahead(plans.clone());
            let mut plans = plans.peekable();
            let first = priority.or_else(|| plans.peek().copied());
            let result = first.map(|plan| issue(plan, Vec::new())).transpose()?;
            let mut owner = open()?;
            let mut reserved = first.map_or(0, peak_bytes);
            let mut peak = reserved;
            let mut ground_error = None;
            if let Some(result) = result {
                if priority.is_some() {
                    // Transfer the verified array first, freeing its CPU budget.
                    // A failed check must still wait for earlier directory entries.
                    match result.recv().context("Ground worker stopped")? {
                        Ok(ready) => upload(&mut owner, ready.material())?,
                        Err(error) => ground_error = Some(error),
                    }
                    reserved = 0;
                } else {
                    plans.next();
                    pending.push_back((reserved, result));
                }
            }
            loop {
                while pending.len() < workers + 1 {
                    let Some(&next) = plans.peek() else { break };
                    if priority.is_some() && next.layers() > 1 {
                        if ground_error.is_some() {
                            break;
                        }
                        plans.next();
                        continue;
                    }
                    let bytes = peak_bytes(next);
                    if !fits(reserved, bytes) {
                        break;
                    }
                    reserved += bytes;
                    let size = (next.layers() == 1).then_some(next.source.region.length);
                    let buffer = buffers.take(size, reserved);
                    peak = peak.max(reserved + buffers.retained);
                    pending.push_back((
                        bytes,
                        issue(plans.next().expect("Peeked material"), buffer)?,
                    ));
                }
                let Some((bytes, result)) = pending.pop_front() else {
                    break;
                };
                let ready = result.recv().context("Material worker stopped")??;
                upload(&mut owner, ready.material())?;
                reserved -= bytes;
                if let Backing::Archive(data) = ready.backing {
                    buffers.release(data);
                }
                debug_assert!(reserved + buffers.retained <= PREFETCH_BYTES);
            }
            if let Some(error) = ground_error {
                return Err(error);
            }
            debug_assert_eq!(reserved, 0);
            Ok((
                owner,
                LoadStats {
                    workers,
                    peak,
                    reused_archive_bytes: buffers.reused,
                    early_ground: priority.is_some(),
                },
            ))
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

    fn load(
        pack: &Pack,
        lean: bool,
        workers: usize,
        mut upload: impl FnMut(Material<'_>) -> Result<()>,
    ) -> Result<LoadStats> {
        materials(pack, lean, workers, |_| Ok(()), |_, m| upload(m)).map(|(_, stats)| stats)
    }

    #[test]
    fn the_owner_stays_local_even_without_work() -> Result<()> {
        let thread = thread::current().id();
        for workers in [0, 1, MAX_WORKERS] {
            let (owner, stats) = prefetch(
                std::iter::empty(),
                workers,
                || Ok(std::rc::Rc::new(thread::current().id())),
                &mut |_, _| unreachable!(),
            )?;
            assert_eq!(*owner, thread);
            assert_eq!(stats.peak, 0);
            assert!(!stats.early_ground);
        }
        Ok(())
    }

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
    fn the_pool_reuses_exact_allocations_and_evicts_before_admission() {
        let mut pool = Buffers::default();
        let first = vec![1; 32];
        let ptr = first.as_ptr();
        pool.release(first);
        pool.release(vec![2; 64]);
        pool.release(Vec::with_capacity(256));
        assert_eq!(pool.retained, 96);
        assert!(pool.take(Some(16), 16).is_empty());
        let data = pool.take(Some(32), PREFETCH_BYTES - 64);
        assert_eq!(data.as_ptr(), ptr);
        assert_eq!((pool.retained, pool.reused), (64, 32));
        assert!(pool.take(None, PREFETCH_BYTES + 1).is_empty());
        assert_eq!(pool.retained, 0);
        assert!(pool.idle.is_empty());
        for _ in 0..MAX_WORKERS + 3 {
            pool.release(vec![0; 32]);
        }
        pool.release(Vec::new());
        assert_eq!(pool.retained, 32 * (MAX_WORKERS + 1) as u64);
        assert_eq!(pool.idle.len(), MAX_WORKERS + 1);
        pool.release(vec![3; 48]);
        assert_eq!(pool.take(Some(48), 48), [3; 48]);
        assert_eq!(pool.retained, 32 * MAX_WORKERS as u64);
        assert!(pool.take(Some(128), PREFETCH_BYTES).is_empty());
        assert_eq!(pool.retained, 0);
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
                if report.early_ground {
                    let slot = expected.iter().position(|m| m.2 == 4).unwrap();
                    assert_eq!(actual[0].2, 4);
                    actual[..=slot].rotate_left(1);
                }
                assert_eq!(actual, expected);
                assert_eq!(report.workers, workers);
                assert_eq!(
                    report.early_ground,
                    workers > 0 && ahead(material_plans(&pack, lean)?).is_some()
                );
                if workers == 0 {
                    assert_eq!(report.reused_archive_bytes, 0);
                    single = report.peak;
                }
                assert!(report.peak <= single.max(PREFETCH_BYTES));
            }
        }
        let single = material_plans(&pack, true)?
            .filter(|plan| plan.layers() == 1 && peak_bytes(*plan) <= PREFETCH_BYTES)
            .min_by_key(|plan| peak_bytes(*plan))
            .context("Missing reusable surface")?;
        let (_, stats) = prefetch(std::iter::repeat_n(single, 3), 1, || Ok(()), &mut |_, _| {
            Ok(())
        })?;
        assert!(stats.reused_archive_bytes >= single.source.region.length);

        let error = materials(
            &pack,
            false,
            MAX_WORKERS + 3,
            |spare| {
                assert_eq!(spare, 3);
                bail!("device failed")
            },
            |_: &mut (), _| unreachable!(),
        )
        .err()
        .context("Unexpected device success")?;
        assert_eq!(error.to_string(), "device failed");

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
        // Corrupt the early read as well as two earlier directory entries.
        // Its completion time must not change which error reaches the owner.
        invalid
            .index
            .materials
            .get_mut("trail")
            .context("Missing ground")?
            .region
            .digest = "0".repeat(64);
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

//! Create independent shader groups on a library miss. Only slot order is persistent.
use super::{
    PROGRAMS, Pass, SUN_CUTOUTS, TileFilter, Variant,
    library::{Cache, States},
    pipeline::{Pipeline, Prepared},
};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use windows::Win32::{
    Graphics::Direct3D12::{ID3D12Device, ID3D12PipelineState},
    System::Threading::{GetCurrentProcess, GetProcessAffinityMask},
};

#[derive(Clone, Copy)]
struct Job {
    pass: Pass,
    tile: TileFilter,
}

fn plan(variant: Variant) -> Result<Vec<Job>> {
    let mut jobs = Vec::with_capacity(PROGRAMS.len() + SUN_CUTOUTS.len() + 1);
    for pass in PROGRAMS {
        ensure!(
            pass as usize == jobs.len(),
            "Unexpected pipeline slot for {pass:?}"
        );
        let pass = match pass {
            Pass::Scene if variant.temporal => Pass::TrackProps,
            Pass::Terrain if variant.temporal => Pass::TrackTerrain,
            Pass::Plants if variant.temporal => Pass::TrackPlants,
            _ => pass,
        };
        jobs.push(Job {
            pass,
            tile: TileFilter::unbiased(if variant.full { 8 } else { 2 }),
        });
    }
    if variant.full {
        for (_, tile) in SUN_CUTOUTS {
            jobs.push(Job {
                pass: Pass::Shadow,
                tile,
            });
        }
    }
    if variant.temporal {
        jobs.push(Job {
            pass: Pass::Accumulate,
            tile: TileFilter::unbiased(2),
        });
    }
    Ok(jobs)
}

// Drivers can serialize simultaneous compiles of the same shader pair.
// Keep sampler variants separate and use the resolved temporal entry points.
fn groups(jobs: &[Job], variant: Variant) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (slot, job) in jobs.iter().enumerate() {
        if let Some(pair) = job.pass.shaders(variant.format)
            && let Some(group) = groups.iter_mut().find(|group| {
                let first = jobs[group[0]];
                first.tile == job.tile && first.pass.shaders(variant.format) == Some(pair)
            })
        {
            group.push(slot);
        } else {
            groups.push(vec![slot]);
        }
    }
    groups
}

fn thread_limit(available: usize, cap: Option<&str>) -> usize {
    // Terrain preparation may still be running during device setup.
    let budget = available.saturating_sub(1).clamp(1, 6);
    cap.and_then(|n| n.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .map_or(budget, |n| budget.min(n))
}

fn process_budget(estimate: usize, mask: usize) -> usize {
    estimate.min(mask.count_ones() as usize).max(1)
}

/// Bound all startup work by the process affinity that Rust may overestimate on Windows.
pub fn startup_parallelism() -> usize {
    let mut process = 0;
    let mut system = 0;
    // SAFETY: The current process pseudo-handle is valid and both outputs are distinct live words.
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) }.is_err() {
        return 1;
    }
    process_budget(
        thread::available_parallelism().map_or(1, usize::from),
        process,
    )
}

pub(super) fn limit() -> usize {
    thread_limit(
        startup_parallelism(),
        env::var("TAKTVALE_PIPELINE_THREADS").ok().as_deref(),
    )
}

// A library can report every PSO as a hit and still render different shadows
// if its producer created root signatures in worker order. Resolve every slot
// before the first PSO on both paths, even for repeated layouts.
fn prepare(device: &ID3D12Device, variant: Variant, jobs: &[Job]) -> Result<Vec<Prepared>> {
    jobs.iter()
        .map(|job| Prepared::new(device, job.pass, variant.format, job.tile))
        .collect()
}

pub(super) struct Cold {
    programs: Vec<Pipeline>,
    states: Vec<ID3D12PipelineState>,
    threads: usize,
}

impl Cold {
    pub(super) fn install(self, cache: &mut Cache) -> Result<Vec<Pipeline>> {
        cache.record(self.threads, self.states)?;
        Ok(self.programs)
    }
}

pub(super) fn cold(device: &ID3D12Device, variant: Variant, threads: usize) -> Result<Cold> {
    let jobs = plan(variant)?;
    let prepared = prepare(device, variant, &jobs)?;
    let batches = groups(&jobs, variant);
    let (ordered, threads) = dispatch(&batches, threads, |slot| {
        let mut recorded = Vec::new();
        let pipeline = prepared[slot]
            .clone()
            .build(
                device,
                variant.split_particles,
                &mut States::Record(&mut recorded),
            )
            .with_context(|| format!("Creating forest pipeline {slot}"))?;
        Ok((pipeline, recorded))
    })?;
    ensure!(
        ordered.len() == jobs.len(),
        "Incomplete forest pipeline set"
    );
    let mut programs = Vec::with_capacity(jobs.len());
    let mut states = Vec::with_capacity(jobs.len() + 1);
    for (program, recorded) in ordered {
        programs.push(program);
        states.extend(recorded);
    }
    Ok(Cold {
        programs,
        states,
        threads,
    })
}

pub(super) fn split(
    variant: Variant,
    mut programs: Vec<Pipeline>,
) -> (Vec<Pipeline>, Option<Pipeline>) {
    let accumulate = if variant.temporal {
        programs.pop()
    } else {
        None
    };
    (programs, accumulate)
}

pub(super) fn pipelines(
    device: &ID3D12Device,
    variant: Variant,
    cache: &mut Cache,
) -> Result<(Vec<Pipeline>, Option<Pipeline>)> {
    let threads = if cache.is_miss() { limit() } else { 1 };
    let programs = if threads == 1 {
        let jobs = plan(variant)?;
        let mut states = States::Library(cache);
        prepare(device, variant, &jobs)?
            .into_iter()
            .enumerate()
            .map(|(slot, ready)| {
                ready
                    .build(device, variant.split_particles, &mut states)
                    .with_context(|| format!("Creating forest pipeline {slot}"))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        cold(device, variant, threads)?.install(cache)?
    };
    Ok(split(variant, programs))
}

fn dispatch<T: Send>(
    groups: &[Vec<usize>],
    threads: usize,
    build: impl Fn(usize) -> Result<T> + Sync,
) -> Result<(Vec<T>, usize)> {
    // This counter only claims groups. Joining publishes each worker's results.
    let next = AtomicUsize::new(0);
    let run = || {
        let mut local = Vec::new();
        while let Some(group) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
            for &slot in group {
                local.push((slot, build(slot)));
            }
        }
        local
    };
    let (mut completed, started) = thread::scope(|scope| -> Result<_> {
        let mut workers = Vec::new();
        for id in 1..threads.min(groups.len()) {
            let Ok(worker) = thread::Builder::new()
                .name(format!("forest-pso-{id}"))
                .stack_size(4 << 20)
                .spawn_scoped(scope, run)
            else {
                // The caller and any existing workers can drain the queue.
                break;
            };
            workers.push(worker);
        }
        let started = workers.len() + 1;
        let mut completed = run();
        let mut panicked = false;
        for worker in workers {
            match worker.join() {
                Ok(local) => completed.extend(local),
                Err(_) => panicked = true,
            }
        }
        ensure!(!panicked, "Forest pipeline worker panicked");
        Ok((completed, started))
    })?;
    completed.sort_unstable_by_key(|(slot, _)| *slot);
    ensure!(
        completed
            .iter()
            .map(|(slot, _)| *slot)
            .eq(0..completed.len()),
        "Invalid forest pipeline slot order"
    );
    let ordered = completed
        .into_iter()
        .map(|(_, value)| value)
        .collect::<Result<_>>()?;
    Ok((ordered, started))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::OUTPUT;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;

    #[test]
    fn startup_respects_sparse_process_affinity_and_smaller_estimates() {
        assert_eq!(process_budget(20, 0b1010_0101), 4);
        assert_eq!(process_budget(20, 0x1ff), 9);
        assert_eq!(process_budget(20, 0x3ff), 10);
        assert_eq!(process_budget(2, usize::MAX), 2);
        assert_eq!(process_budget(20, 0), 1);
    }

    #[test]
    fn limits_reserve_stream_capacity_and_never_raise_the_budget() {
        for (available, expected) in [(0, 1), (1, 1), (2, 1), (4, 3), (7, 6), (32, 6)] {
            for cap in [None, Some("0"), Some("-1"), Some("invalid"), Some("128")] {
                assert_eq!(thread_limit(available, cap), expected);
            }
            assert_eq!(thread_limit(available, Some("1")), 1);
            assert_eq!(thread_limit(available, Some("4")), expected.min(4));
        }
    }

    #[test]
    fn only_matching_shader_pairs_and_samplers_share_a_group() -> Result<()> {
        use Pass::*;
        for bits in 0..16 {
            let variant = Variant {
                full: bits & 1 != 0,
                temporal: bits & 2 != 0,
                split_particles: bits & 4 != 0,
                format: if bits & 8 != 0 {
                    OUTPUT
                } else {
                    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
                },
            };
            let jobs = plan(variant)?;
            let batches = groups(&jobs, variant);
            let mut slots: Vec<_> = batches.iter().flatten().copied().collect();
            slots.sort_unstable();
            let count =
                PROGRAMS.len() + 2 * usize::from(variant.full) + usize::from(variant.temporal);
            assert!(slots.into_iter().eq(0..count));
            let pairs: Vec<_> = batches
                .iter()
                .filter(|g| g.len() > 1)
                .map(|g| g.iter().map(|&slot| jobs[slot].pass).collect::<Vec<_>>())
                .collect();
            if variant.temporal {
                assert_eq!(pairs, [[ReflectionSky, Sky], [Finish, Film]]);
                assert_eq!(jobs[Scene as usize].pass, TrackProps);
                assert_eq!(jobs[Terrain as usize].pass, TrackTerrain);
                assert_eq!(jobs[Plants as usize].pass, TrackPlants);
                assert_eq!(jobs.last().unwrap().pass, Accumulate);
            } else {
                assert_eq!(
                    pairs,
                    [
                        [Reflection, Scene],
                        [ReflectionSky, Sky],
                        [Finish, Film],
                        [Terrain, TerrainMirror],
                        [Plants, PlantsMirror],
                    ]
                );
            }
            if variant.full {
                for (index, (_, tile)) in SUN_CUTOUTS.into_iter().enumerate() {
                    let job = jobs[PROGRAMS.len() + index];
                    assert_eq!(job.pass, Shadow);
                    assert_eq!(job.tile, tile);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn reordered_groups_stay_together_and_return_in_slot_order() -> Result<()> {
        let groups = [vec![3, 0], vec![2, 1]];
        for limit in [1, 2, 6] {
            let (result, started) =
                dispatch(&groups, limit, |slot| Ok((slot, thread::current().id())))?;
            assert!((1..=limit.min(groups.len())).contains(&started));
            assert!(result.iter().map(|v| v.0).eq(0..4));
            assert_eq!(result[0].1, result[3].1);
            assert_eq!(result[1].1, result[2].1);
            let error = dispatch(&groups, limit, |slot| {
                ensure!(slot % 2 == 1, "failed at {slot}");
                Ok(slot)
            })
            .unwrap_err();
            assert_eq!(error.to_string(), "failed at 0");
        }
        Ok(())
    }
}

//! Startup budgets shared by the native forest and painted stages.
use std::{env, thread};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};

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

#[cfg(test)]
mod tests {
    use super::*;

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
}

//! Windows host services. Dedicated servers do not depend on this crate.

#[cfg(feature = "player")]
pub mod player;

#[cfg(all(windows, feature = "sound"))]
pub mod sound;

#[cfg(all(windows, feature = "window"))]
pub mod window;

#[cfg(any(test, windows))]
fn process_budget(estimate: usize, mask: usize) -> usize {
    estimate.min(mask.count_ones() as usize).max(1)
}

/// Cap the startup estimate by the process affinity mask. An empty mask or
/// a failed query leaves the startup work on the caller.
#[cfg(windows)]
pub fn startup_parallelism() -> usize {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};

    let mut process = 0;
    let mut system = 0;
    // SAFETY: The current process pseudo-handle is valid and both outputs are distinct live words.
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) }.is_err() {
        return 1;
    }
    process_budget(
        std::thread::available_parallelism().map_or(1, usize::from),
        process,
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
        assert_eq!(process_budget(20, 0x10), 1);
        assert_eq!(process_budget(0, usize::MAX), 1);
    }
}

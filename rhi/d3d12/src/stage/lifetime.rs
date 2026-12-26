//! Run each ignored test alone in a fresh process without a window or scene.
use super::*;
use serde_json::json;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetProcessIoCounters, GetThreadTimes, IO_COUNTERS,
};

pub(super) fn counters() -> Result<(IO_COUNTERS, u64)> {
    let mut io = IO_COUNTERS::default();
    let (mut creation, mut exit, mut kernel, mut user) = Default::default();
    // SAFETY: Both pseudo-handles refer to the caller and all outputs are distinct and live.
    unsafe {
        GetProcessIoCounters(GetCurrentProcess(), &mut io)?;
        GetThreadTimes(
            GetCurrentThread(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )?;
    }
    let ticks =
        [kernel, user].map(|v| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime));
    Ok((io, ticks[0] + ticks[1]))
}

pub(super) fn open(adapter: crate::Adapter) -> Result<(Platform, Value)> {
    let (before, cpu) = counters()?;
    let start = Instant::now();
    let (platform, calls) = Platform::open_timed(Options {
        adapter,
        ..Options::default()
    })?;
    let elapsed = start.elapsed();
    let (after, used) = counters()?;
    platform.healthy()?;
    Ok((
        platform,
        json!({
            "open_us":elapsed.as_micros(),
            "opening_thread_cpu_us":(used - cpu) / 10,
            "factory_us":calls.factory.as_micros(),
            "selection_us":calls.adapters.as_micros(),
            "attempts":calls.attempts,
            "create_us":calls.create.as_micros(),
            "process_reads":after.ReadOperationCount - before.ReadOperationCount,
            "process_read_bytes":after.ReadTransferCount - before.ReadTransferCount,
        }),
    ))
}

fn compare(adapter: crate::Adapter) -> Result<()> {
    let (first, cold) = open(adapter)?;
    let (live, repeated) = open(adapter)?;
    ensure!(
        first.device == live.device,
        "Device identity changed while held"
    );
    let identity = first.describe()?;
    let release = Instant::now();
    drop(live);
    drop(first);
    let release = release.elapsed();
    let (again, reopened) = open(adapter)?;
    let checked = again.describe()?;
    ensure!(
        identity["luid"] == checked["luid"],
        "Adapter changed after release"
    );
    println!(
        "{}",
        json!({
            "adapter":identity,"first":cold,"while_held":repeated,
            "release_us":release.as_micros(),"after_release":reopened
        })
    );
    Ok(())
}

#[test]
#[ignore = "run alone on D3D12 hardware"]
fn hardware() -> Result<()> {
    compare(crate::Adapter::Hardware)
}

#[test]
#[ignore = "run alone with the Windows software adapter"]
fn warp() -> Result<()> {
    compare(crate::Adapter::Warp)
}

#[test]
#[ignore = "run alone on D3D12 hardware"]
fn first_queue() -> Result<()> {
    let (platform, first) = open(crate::Adapter::Hardware)?;
    let device = &platform.device;
    let (before, cpu) = counters()?;
    let (raw, create) = create_direct(device)?;
    let (after, used) = counters()?;
    let start = Instant::now();
    let queue = Queue::attach(device, raw)?;
    let attach = start.elapsed();
    platform.healthy()?;
    println!(
        "{}",
        json!({
            "adapter":platform.describe()?,
            "first":first,
            "create_command_queue_us":create.as_micros(),
            "queue_thread_cpu_us":(used - cpu) / 10,
            "queue_process_reads":after.ReadOperationCount - before.ReadOperationCount,
            "attach_us":attach.as_micros(),
            "timestamp_hz":queue.frequency,
        })
    );
    Ok(())
}

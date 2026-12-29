use super::super::symbols::named_symbol;
use super::{PLAYER, call};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

#[cfg(target_os = "linux")]
fn image_bias(pid: u32, image: &Path, receipt: &Value) -> Result<Option<u64>> {
    const AT_ENTRY: u64 = 9;
    let entry = u64::from_str_radix(
        receipt["entry_rva"]
            .as_str()
            .context("missing entry point")?,
        16,
    )?;
    let dir = std::path::PathBuf::from(format!("/proc/{pid}"));
    let exe = match fs::read_link(dir.join("exe")) {
        Ok(exe) => exe,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if exe != image.canonicalize()? {
        return Ok(None);
    }
    let aux = fs::read(dir.join("auxv"))?;
    let (pairs, tail) = aux.as_chunks::<16>();
    ensure!(tail.is_empty(), "incomplete auxiliary vector");
    let Some(pair) = pairs
        .iter()
        .find(|pair| pair[..8] == AT_ENTRY.to_le_bytes())
    else {
        return Ok(None);
    };
    let runtime = u64::from_le_bytes(pair[8..].try_into()?);
    if runtime == 0 {
        return Ok(None);
    }
    Ok(Some(
        runtime
            .checked_sub(entry)
            .context("invalid ELF load bias")?,
    ))
}

#[cfg(windows)]
fn image_bias(pid: u32, _: &Path, _: &Value) -> Result<Option<u64>> {
    let shell =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").context("missing system root")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let query = format!(
        r#"
$ErrorActionPreference = 'Stop'
$module = (Get-Process -Id {pid}).MainModule
if ($null -eq $module) {{ exit 3 }}
$module.BaseAddress.ToInt64()
"#
    );
    let out = Command::new(shell)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &query,
        ])
        .output()?;
    if out.status.code() == Some(3) {
        return Ok(None);
    }
    ensure!(out.status.success(), "module query failed ({})", out.status);
    let base = std::str::from_utf8(&out.stdout)?.trim().parse::<u64>()?;
    Ok((base != 0).then_some(base))
}

fn load_bias(child: &mut Child, image: &Path, receipt: &Value) -> Result<u64> {
    // A just-spawned child can expose auxv without the program entry.
    // Give a slow shell a second attempt regardless of its startup time.
    let attempts = if cfg!(windows) { 4 } else { 200 };
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(status) = child.try_wait()? {
            anyhow::bail!("player exited before module lookup ({status})");
        }
        if let Some(bias) = image_bias(child.id(), image, receipt)? {
            return Ok(bias);
        }
    }
    anyhow::bail!("player module unavailable after {attempts} attempts")
}

pub(super) fn check(install: &Path, archive: &Path, receipt: &Value) -> Result<Value> {
    let image = install.join(PLAYER);
    let mut child = Command::new(&image)
        .args(["advance", "1"])
        .current_dir(install)
        .env("RUST_BACKTRACE", "full")
        .env_remove("_NT_SYMBOL_PATH")
        .env_remove("_NT_ALT_SYMBOL_PATH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // The player is waiting on stdin. Break its output pipe, then let it
    // report the missing launch data without sending any keys.
    let bias = load_bias(&mut child, &image, receipt);
    drop(child.stdout.take());
    let output = child.wait_with_output()?;
    let bias = bias.with_context(|| format!("module lookup failed (player {})", output.status))?;
    let trace = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.code() == Some(101),
        "expected panic exit, got {}",
        output.status
    );
    let (message, stack) = trace
        .split_once("stack backtrace:")
        .context("missing panic trace")?;
    ensure!(
        message.contains("failed printing to stdout"),
        "expected a broken output pipe panic"
    );
    ensure!(!stack.contains("stack backtrace:"), "multiple panic traces");
    // These are saved x86-64 return addresses. Use the last byte of the
    // call even when the next instruction is outside the caller.
    let frames: Vec<_> = stack
        .trim()
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let (index, rest) = line.trim().split_once(':')?;
            let index = index.parse::<usize>().ok()?;
            let address = rest.split_ascii_whitespace().next()?.strip_prefix("0x")?;
            let site = u64::from_str_radix(address, 16)
                .ok()?
                .checked_sub(1)?
                .checked_sub(bias)?;
            Some((index, site))
        })
        .collect();
    let map = fs::read(archive.join("player.map"))?;
    let digest = Path::new(
        receipt["record_blake3_256"]
            .as_str()
            .context("missing receipt")?,
    );
    let locate = |elf: &[u8], pe: &[u8]| -> Result<usize> {
        let (line, start, end) = named_symbol(&map, elf, pe)?;
        let range = start..end.context("missing upper bound for PE caller")?;
        let mut candidates = frames.iter().filter(|&&(_, site)| range.contains(&site));
        let &(index, site) = candidates.next().context("missing caller in panic trace")?;
        ensure!(
            site > start && candidates.next().is_none(),
            "expected one interior call site"
        );
        let lookup = call(
            "locate-symbol",
            &[&image, archive, digest, Path::new(&format!("{site:x}"))],
            &[],
            true,
        )?;
        let expected = json!({
            "line": line,
            "symbol_rva": format!("{start:x}"),
            "displacement": site - start,
            "nearest_only": cfg!(windows)
        });
        ensure!(
            lookup["match"] == expected,
            "unexpected symbol for panic frame"
        );
        Ok(index)
    };
    let print = locate(b"std::io::stdio::_print", b"_3std2io5stdio6__print")
        .context("locate output call")?;
    let game = locate(
        b"taktvale_crossing::command",
        b"_17taktvale_crossing7command",
    )
    .context("locate game caller")?;
    ensure!(
        game == print + 1,
        "expected the game to call the output routine"
    );
    Ok(json!({"matched_frames":2,"nearest_only":cfg!(windows)}))
}

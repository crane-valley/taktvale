//! Reproduce the layout-based prefilter on one packed forest mesh page.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    io::{self, IsTerminal, Read, Write},
    ops::Range,
    process::ExitCode,
};

const BLOCK: usize = 65536;
const MAX_PAGE: usize = 8 << 20;
const MAX_GROUPS: usize = 16;

struct Layout {
    vertices: Vec<Range<usize>>,
    bytes: usize,
}

impl Layout {
    fn parse(groups: &[impl AsRef<OsStr>]) -> Result<Self> {
        ensure!(
            (1..=MAX_GROUPS).contains(&groups.len()),
            "Expected 1 to 16 VERTICES:INDICES groups"
        );
        let mut vertices = Vec::with_capacity(groups.len());
        let mut bytes = 0;
        for (i, group) in groups.iter().enumerate() {
            let (v, n) = group
                .as_ref()
                .to_str()
                .and_then(|s| s.split_once(':'))
                .with_context(|| format!("Expected VERTICES:INDICES at group {i}"))?;
            let count = |s: &str, limit: usize| {
                s.parse::<usize>()
                    .ok()
                    .filter(|count| (3..=limit).contains(count) && s == count.to_string())
                    .with_context(|| format!("Invalid count at group {i}"))
            };
            let v = count(v, 1_500_000)?;
            let n = count(n, 4_500_000)?;
            ensure!(
                n.is_multiple_of(3),
                "Expected triangle indices at group {i}"
            );
            let end = bytes + v * 36;
            vertices.push(bytes..end);
            bytes = end + n * 4;
            ensure!(bytes <= MAX_PAGE, "Mesh page exceeds 8 MiB");
        }
        Ok(Self { vertices, bytes })
    }

    fn selector(&self, block: Range<usize>) -> u8 {
        let count: usize = self
            .vertices
            .iter()
            .map(|span| {
                span.end
                    .min(block.end)
                    .saturating_sub(span.start.max(block.start))
            })
            .sum();
        if count >= block.len().div_ceil(2) {
            7
        } else {
            5
        }
    }
}

fn stride(selector: u8) -> Result<usize> {
    match selector {
        7 => Ok(36),
        5 => Ok(4),
        _ => anyhow::bail!("Unknown filter selector"),
    }
}

fn filter(block: &[u8], selector: u8, output: &mut Vec<u8>) -> Result<()> {
    let step = stride(selector)?;
    for column in 0..step {
        let mut previous = 0;
        for &byte in block.iter().skip(column).step_by(step) {
            output.push(byte.wrapping_sub(previous));
            previous = byte;
        }
    }
    Ok(())
}

fn restore(filtered: &[u8], selector: u8) -> Result<Vec<u8>> {
    let step = stride(selector)?;
    let mut block = vec![0; filtered.len()];
    let mut cursor = 0;
    for column in 0..step {
        let mut previous = 0_u8;
        for pos in (column..block.len()).step_by(step) {
            previous = previous.wrapping_add(filtered[cursor]);
            block[pos] = previous;
            cursor += 1;
        }
    }
    Ok(block)
}

fn prepare(layout: &Layout, mut input: impl Read) -> Result<(Value, Vec<u8>)> {
    let mut raw = vec![0; layout.bytes];
    input.read_exact(&mut raw).context("Incomplete mesh page")?;
    ensure!(input.read(&mut [0])? == 0, "Trailing mesh data");
    let mut stream = Vec::with_capacity(raw.len() + raw.len().div_ceil(BLOCK));
    let mut selectors = Vec::new();
    for (index, block) in raw.chunks(BLOCK).enumerate() {
        let start = index * BLOCK;
        let selector = layout.selector(start..start + block.len());
        selectors.push(selector);
        stream.push(selector);
        filter(block, selector, &mut stream)?;
    }
    for (i, record) in stream.chunks(BLOCK + 1).enumerate().rev() {
        let decoded = restore(&record[1..], record[0])?;
        let start = i * BLOCK;
        ensure!(
            decoded == raw[start..(start + BLOCK).min(raw.len())],
            "Block {i} mismatch"
        );
    }
    let report = json!({
        "ok": true,
        "block_bytes": BLOCK,
        "selectors": selectors,
        "input_bytes": raw.len(),
        "input_blake3": blake3::hash(&raw).to_hex().to_string(),
        "filtered_bytes": stream.len(),
        "filtered_blake3": blake3::hash(&stream).to_hex().to_string(),
        "roundtrip_verified": true,
    });
    Ok((report, stream))
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    let emit = args.next_if(|arg| arg == "--emit").is_some();
    let groups: Vec<_> = args.take(MAX_GROUPS + 1).collect();
    let mut stdout = io::stdout().lock();
    let result = (|| -> Result<_> {
        ensure!(
            !emit || !stdout.is_terminal(),
            "Redirect binary output to a pipe or file"
        );
        let layout = Layout::parse(&groups)?;
        prepare(&layout, io::stdin().lock())
    })();
    match result {
        Ok((report, data)) => {
            let written = if emit {
                stdout.write_all(&data)
            } else {
                writeln!(stdout, "{report}")
            };
            if written.and_then(|_| stdout.flush()).is_ok() {
                return ExitCode::SUCCESS;
            }
        }
        Err(error) => {
            let message = json!({"ok": false, "error": format!("{error:#}")});
            if emit {
                let _ = writeln!(io::stderr(), "{message}");
            } else {
                let _ = writeln!(stdout, "{message}");
            }
        }
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cover_exactly_one_bounded_page() {
        for bad in [
            "",
            "3",
            "0:3",
            "3:2",
            "3:4",
            "+3:3",
            "3:03",
            "3:3:3",
            "1500001:3",
            "3:4500000",
        ] {
            assert!(Layout::parse(&[bad]).is_err(), "{bad}");
        }
        assert!(Layout::parse(&["3:3"; 17]).is_err());
        assert!(Layout::parse(&["200000:3", "200000:3"]).is_err());
        let layout = Layout::parse(&["3:3"]).unwrap();
        for len in [119, 121] {
            assert!(prepare(&layout, &vec![0; len][..]).is_err());
        }
    }

    #[test]
    fn includes_partial_groups_and_ties_favor_vertices() {
        let layout = Layout::parse(&["3:27", "3:27"]).unwrap();
        assert_eq!(layout.bytes, 432);
        assert_eq!(layout.selector(0..216), 7);
        assert_eq!(layout.selector(1..216), 5);
        assert_eq!(layout.selector(100..323), 7);
        assert_eq!(layout.selector(108..324), 7);
        assert_eq!(layout.selector(108..325), 5);
    }

    #[test]
    fn fixed_vectors_cover_partial_columns_and_modular_subtraction() {
        let input = [255, 2, 9, 4, 0, 1, 9, 5, 253];
        let expected = [255, 1, 253, 2, 255, 9, 0, 4, 1];
        let mut output = Vec::new();
        filter(&input, 5, &mut output).unwrap();
        assert_eq!(output, expected);
        assert_eq!(restore(&expected, 5).unwrap(), input);
        assert!(restore(&expected, 6).is_err());
        let mut vertices = vec![0; 37];
        vertices[0] = 7;
        vertices[36] = 5;
        output.clear();
        filter(&vertices, 7, &mut output).unwrap();
        assert_eq!(output[..2], [7, 254]);
        assert_eq!(restore(&output, 7).unwrap(), vertices);
    }

    #[test]
    fn final_block_decodes_without_the_previous_block() {
        let layout = Layout::parse(&["1820:9"]).unwrap();
        let mut raw = vec![0; layout.bytes];
        blake3::Hasher::new().finalize_xof().fill(&mut raw);
        let (report, stream) = prepare(&layout, raw.as_slice()).unwrap();
        assert_eq!(report["selectors"], json!([7, 5]));
        assert_eq!(stream.len(), raw.len() + 2);
        assert_eq!(stream[BLOCK + 1], 5);
        assert_eq!(restore(&stream[BLOCK + 2..], 5).unwrap(), raw[BLOCK..]);
    }
}

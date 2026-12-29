//! A linker map stays in a separate private directory. Only an independently
//! pinned receipt can associate it with the final, possibly signed player.
use super::{package, path, pin, player};
use crate::{read_bounded, store};
use anyhow::{Context, Result, ensure};
use object::{Object, ObjectSection, SectionKind};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

const MAP: &str = "player.map";
const RECORD: &str = "record.json";
const LIMIT: usize = 128 << 20;

/// Pass only to the final compiler invocation. Dependencies and build
/// scripts must never race to populate the same map.
pub(super) fn linker_args(dest: &Path) -> Result<Vec<String>> {
    let name = dest.to_str().context("expected UTF-8 archive path")?;
    ensure!(
        !name.contains(['\r', '\n', '\x1f']),
        "unsupported archive path"
    );
    #[cfg(windows)]
    {
        ensure!(cfg!(target_env = "msvc"), "unsupported Windows linker");
        // Relinking with a fresh map must not rewrite the PE timestamp
        // solely because an otherwise identical build ran a second later.
        Ok(vec![
            "-Clink-arg=/Brepro".to_string(),
            format!("-Clink-arg=/MAP:{name}"),
        ])
    }
    #[cfg(not(windows))]
    Ok(vec![
        "-Clink-arg=-Xlinker".to_string(),
        format!("-Clink-arg=-Map={name}"),
    ])
}

fn number(bytes: &[u8]) -> Option<u64> {
    if !(1..=16).contains(&bytes.len()) || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u64::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()
}

fn pe_position(value: &[u8]) -> Option<(u64, u64)> {
    if value.len() != 13 || value[4] != b':' {
        return None;
    }
    Some((number(&value[..4])?, number(&value[5..])?))
}

fn address(row: &[u8], pe: bool) -> Option<(u64, Option<u64>)> {
    let mut words = row.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty());
    let first = words.next()?;
    if pe {
        pe_position(first)?;
        words.next()?;
        let start = number(words.next()?)?;
        return (words.next()? == b"f").then_some((start, None));
    }
    let start = number(first)?;
    number(words.next()?)?;
    let size = number(words.next()?)?;
    if words.next()? != b"1" {
        return None;
    }
    // The pinned 64-bit ELF linker indents output, input and symbol
    // names by 0, 8 and 16 spaces after the alignment field.
    let suffix = row.get(48..)?.strip_prefix(&[b' '; 17])?;
    if suffix.first()?.is_ascii_whitespace() {
        return None;
    }
    Some((start, Some(size)))
}

struct Inspection {
    record: Value,
    hit: Option<Value>,
}

fn inspect(image: &[u8], map: &[u8], query: Option<u64>) -> Result<Inspection> {
    let format = player::audit(image, &[])?;
    let file = object::File::parse(image)?;
    let pe = format == "pe64";
    let base = file.relative_address_base();
    let entry = file
        .entry()
        .checked_sub(base)
        .context("invalid entry address")?;
    let stamp = match &file {
        object::File::Pe64(pe) => Some(u64::from(
            pe.nt_headers()
                .file_header
                .time_date_stamp
                .get(object::LittleEndian),
        )),
        _ => None,
    };
    let mut entry_position = None;
    let mut code = Vec::new();
    let mut elf_sections = std::collections::BTreeMap::new();
    for section in file
        .sections()
        .filter(|s| s.kind() == SectionKind::Text && s.size() > 0)
    {
        let start = section
            .address()
            .checked_sub(base)
            .context("invalid code section")?;
        let end = start
            .checked_add(section.size())
            .context("invalid code extent")?;
        if (start..end).contains(&entry) {
            entry_position = Some((section.index().0 as u64, entry - start));
        }
        if !pe {
            ensure!(
                elf_sections
                    .insert(section.name_bytes()?, (start, section.size()))
                    .is_none(),
                "ambiguous code section"
            );
        }
        code.push((start..end, section.index().0 as u64));
    }
    code.sort_by_key(|(range, _)| range.start);
    ensure!(
        code.windows(2).all(|pair| pair[0].0.end <= pair[1].0.start),
        "overlapping code sections"
    );
    let section = |offset| {
        let i = code.partition_point(|(r, _)| r.end <= offset);
        code.get(i).filter(|(r, _)| r.contains(&offset))
    };
    ensure!(section(entry).is_some(), "missing entry section");
    if let Some(pc) = query {
        ensure!(section(pc).is_some(), "address outside player code");
    }

    let mut header = false;
    let mut stamp_checked = false;
    let mut entry_checked = false;
    let mut count = 0usize;
    let mut nearest = None;
    for (i, row) in map.split(|b| *b == b'\n').enumerate() {
        if pe {
            let row = row.trim_ascii();
            if let Some(value) = row.strip_prefix(b"Timestamp is ") {
                let time = value
                    .split(u8::is_ascii_whitespace)
                    .find(|s| !s.is_empty())
                    .and_then(number);
                ensure!(
                    !stamp_checked && time.is_some() && time == stamp,
                    "unexpected map timestamp"
                );
                stamp_checked = true;
                continue;
            }
            if let Some(value) = row.strip_prefix(b"entry point at ") {
                ensure!(
                    !entry_checked && pe_position(value.trim_ascii()) == entry_position,
                    "unexpected map entry"
                );
                entry_checked = true;
                continue;
            }
            if let Some(value) = row.strip_prefix(b"Preferred load address is ") {
                ensure!(
                    number(value) == Some(base) && !header,
                    "unexpected map base"
                );
                header = true;
                continue;
            }
        } else if i == 0 {
            header = row
                .split(u8::is_ascii_whitespace)
                .filter(|w| !w.is_empty())
                .eq([
                    b"VMA".as_slice(),
                    b"LMA",
                    b"Size",
                    b"Align",
                    b"Out",
                    b"In",
                    b"Symbol",
                ]);
            continue;
        }
        if !pe
            && let Some(name) = row.get(49..)
            && let Some((start, length)) = elf_sections.remove(name.trim_ascii_end())
        {
            let mut words = row.split(u8::is_ascii_whitespace).filter(|s| !s.is_empty());
            ensure!(
                words.next().and_then(number) == Some(start)
                    && words.nth(1).and_then(number) == Some(length),
                "unexpected map section"
            );
            continue;
        }
        let Some((absolute, size)) = address(row, pe) else {
            continue;
        };
        let Some(rva) = absolute.checked_sub(base) else {
            continue;
        };
        let Some((region, index)) = section(rva) else {
            continue;
        };
        if pe {
            let pos = row.trim_ascii_start().get(..13).and_then(pe_position);
            ensure!(
                pos == Some((*index, rva - region.start)),
                "unexpected map position"
            );
        }
        if size.is_some_and(|n| n > region.end - rva) {
            continue;
        }
        if !pe && rva == entry {
            entry_checked = true;
        }
        // A zero-size startup label can confirm the entry point without
        // establishing an extent that could answer a lookup.
        if size == Some(0) {
            continue;
        }
        count += 1;
        if let Some(pc) = query
            && rva <= pc
            && region.contains(&pc)
            && size.is_none_or(|n| pc - rva < n)
            && nearest.is_none_or(|(best, _)| rva > best)
        {
            nearest = Some((rva, i + 1));
        }
    }
    ensure!(
        header && entry_checked && (!pe || stamp_checked) && elf_sections.is_empty() && count > 0,
        "expected a supported link map with code symbols"
    );
    let hit = if let Some(pc) = query {
        let (start, line) = nearest.context("no symbol for this code address")?;
        Some(json!({"line":line,"symbol_rva":format!("{start:x}"),
            "displacement":pc-start,"nearest_only":pe}))
    } else {
        None
    };
    let record = json!({"format":"taktvale.symbols.v1","image":format,"entry_rva":format!("{entry:x}"),
        "player_blake3_256":blake3::hash(image).to_hex().as_str(),
        "map_blake3_256":blake3::hash(map).to_hex().as_str(),"map_bytes":map.len(),"code_symbols":count});
    Ok(Inspection { record, hit })
}

fn contents(root: &Path, file: &Path, query: Option<u64>) -> Result<Inspection> {
    let player = read_bounded(file, player::LIMIT)?;
    let map = read_bounded(&root.join(MAP), LIMIT)?;
    inspect(&player, &map, query)
}

fn inventory(root: &Path) -> Result<()> {
    let mut names = vec![MAP, RECORD];
    for item in fs::read_dir(root)? {
        let name = item?.file_name();
        let pos = names
            .iter()
            .position(|s| name == *s)
            .context("unexpected symbol archive entry")?;
        names.swap_remove(pos);
    }
    ensure!(names.is_empty(), "missing symbol archive entry");
    Ok(())
}

fn save_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(super) fn collect(pending: &Path) -> Result<()> {
    let root = pending.parent().context("missing map parent")?;
    let bytes = read_bounded(pending, LIMIT)?;
    save_private(&root.join(MAP), &bytes)?;
    fs::remove_file(pending)?;
    Ok(())
}

pub(super) fn finish(root: &Path, file: &Path, expected: blake3::Hash) -> Result<Value> {
    let checked = contents(root, file, None)?;
    ensure!(
        checked.record["player_blake3_256"] == expected.to_hex().as_str(),
        "symbol player changed"
    );
    let bytes = serde_json::to_vec(&checked.record)?;
    save_private(&root.join(RECORD), &bytes)?;
    #[cfg(unix)]
    {
        File::open(root)?.sync_all()?;
        File::open(root.parent().context("missing archive parent")?)?.sync_all()?;
    }
    let digest = blake3::hash(&bytes);
    verify(root, file, digest, None)
}

fn verify(root: &Path, file: &Path, digest: blake3::Hash, query: Option<u64>) -> Result<Value> {
    inventory(root)?;
    let bytes = read_bounded(&root.join(RECORD), 4096)?;
    ensure!(blake3::hash(&bytes) == digest, "symbol receipt mismatch");
    let checked = contents(root, file, query)?;
    ensure!(
        serde_json::from_slice::<Value>(&bytes)? == checked.record,
        "symbol archive or player mismatch"
    );
    let mut report = json!({"ok":true, "record_blake3_256":digest.to_hex().as_str(),
        "code_symbols":checked.record["code_symbols"],"entry_rva":checked.record["entry_rva"]});
    if let Some(hit) = checked.hit {
        report["match"] = hit;
    }
    Ok(report)
}

pub(super) fn check(
    file: &Path,
    archive: &Path,
    receipt: &str,
    query: Option<&str>,
) -> Result<Value> {
    let address = query
        .map(|v| number(v.as_bytes()).context("expected a hexadecimal code address"))
        .transpose()?;
    verify(
        &store::directory(archive)?,
        &path(file)?,
        pin(receipt)?,
        address,
    )
}

pub(super) fn reserve(
    output: Option<&Path>,
    publish: impl FnOnce(Option<&Path>) -> Result<Value>,
) -> Result<Value> {
    match output {
        Some(dir) => package::reserve(dir, |root| publish(Some(root))),
        None => publish(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_non_code_and_incomplete_rows() {
        assert_eq!(
            address(b" 0001:00000030 f1 0000000140001030 f player.obj", true),
            Some((0x140001030, None))
        );
        assert_eq!(
            address(b" 0001:00000030 f1 0000000140001030 data.obj", true),
            None
        );
        assert_eq!(
            address(
                b"           14990            14990       12     1                 fixture::render",
                false
            ),
            Some((0x14990, Some(0x12)))
        );
        assert_eq!(
            address(
                b"           14990            14990       12     1         sample.o:(custom_code)",
                false
            ),
            None
        );
        assert_eq!(
            address(
                b"           14990            14990        0     1                 _start",
                false
            ),
            Some((0x14990, Some(0)))
        );
        assert_eq!(number(b"-1"), None);
        assert_eq!(number(b"10000000000000000"), None);
    }
}

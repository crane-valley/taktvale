//! Check UTF-8 and UTF-16LE build markers without copying the whole player.
use anyhow::{Result, bail};
use memchr::memmem;

const CHUNK: usize = 1 << 20;

fn fold(byte: u8) -> u8 {
    if byte == b'\\' {
        b'/'
    } else {
        byte.to_ascii_lowercase()
    }
}

pub(super) fn audit(data: &[u8], roots: &[String]) -> Result<()> {
    let common = [
        ("/home/", "home directory"),
        ("/users/", "user directory"),
        ("/.cargo/", "Cargo directory"),
        (".pdb\0", "PDB reference"),
    ];
    // Adjacent string literals may be packed without a separator. Never
    // suppress a known root based on a prefix or suffix in the image.
    let known = roots.iter().map(|root| {
        let path = root.trim_end_matches(std::path::is_separator);
        let label = if path.starts_with('/') && !path[1..].contains('/') {
            "ambiguous short root, use a deeper build directory"
        } else {
            "build root"
        };
        (path, label)
    });
    let mut patterns = Vec::new();
    for (text, label) in common.into_iter().chain(known) {
        let narrow = text.bytes().map(fold).collect::<Vec<_>>();
        let wide = text
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .map(fold)
            .collect();
        patterns.extend([(narrow, "UTF-8", label), (wide, "UTF-16LE", label)]);
    }
    patterns.sort_unstable();
    patterns.dedup();
    let overlap = patterns.iter().map(|p| p.0.len()).max().unwrap_or(0);
    let mut folded = Vec::new();
    for start in (0..data.len()).step_by(CHUNK) {
        let end = (start + CHUNK + overlap).min(data.len());
        folded.clear();
        folded.extend(data[start..end].iter().copied().map(fold));
        for (needle, encoding, label) in &patterns {
            if let Some(pos) = memmem::find(&folded, needle) {
                let offset = start + pos;
                bail!("possible development path at byte {offset} ({encoding}, {label})");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{CHUNK, audit};

    #[test]
    fn packed_literals_cannot_mask_a_build_root() {
        let roots = [String::from("/src/"), String::from("/game")];
        for text in [
            "value/src/private.rs",
            "š/src/private.rs",
            "/gamesrc/main.rs",
            "@tv-game/lib.rs/src/private.rs",
            "foo@tv-1/src/private.rs",
            "/srv/rustc/game/secret.rs",
            "/rust/deps/x/src/lib.rs",
        ] {
            let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            for data in [text.as_bytes(), &wide] {
                let error = audit(data, &roots).unwrap_err().to_string();
                assert!(error.contains("ambiguous short root"));
                assert!(!error.contains("/src"));
            }
        }
        assert!(audit(b"@tv-game/src/main.rs", &["/src/game".to_owned()]).is_ok());
    }

    #[test]
    fn mixed_case_and_split_markers_are_detected() {
        let roots = [String::from(r"C:\Studio\Game")];
        let offset = CHUNK - 3;
        let at = format!("byte {offset} ");
        for (text, skip) in [
            (r"C:\USerS\example\file", 2),
            ("c:/studio/Game/src", 0),
            ("player.Pdb\0", 6),
        ] {
            let mut data = vec![0; offset - skip];
            data.extend(text.as_bytes());
            let error = audit(&data, &roots).unwrap_err().to_string();
            assert!(error.contains(&at) && error.contains("UTF-8"), "{error}");
            data.truncate(offset - 2 * skip);
            data.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            let error = audit(&data, &roots).unwrap_err().to_string();
            assert!(error.contains(&at) && error.contains("UTF-16LE"), "{error}");
        }
    }
}

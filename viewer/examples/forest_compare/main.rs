#[path = "../../src/expedition/creek/exact.rs"]
mod exact;
mod experiment;
mod gallery;
mod images;
mod scenario;
mod stability;
mod timing;

use anyhow::{Context, Result, bail, ensure};
use experiment::Subject;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (exact, args) = match args.as_slice() {
        [flag, rest @ ..] if flag == "--exact" => {
            ensure!(
                rest.first()
                    .is_some_and(|op| op == "images" || op == "pack-images"),
                "Use --exact with images or pack-images"
            );
            (true, rest)
        }
        args => (false, args),
    };
    let comparison = match args {
        [cmd, base, other, extra @ ..]
            if (cmd == "images" || cmd == "pack-images") && extra.len() <= 1 =>
        {
            ensure!(
                !args.iter().any(|arg| arg == "--exact"),
                "Place --exact once before images or pack-images"
            );
            images::compare(
                if cmd == "pack-images" {
                    Subject::Pack
                } else {
                    Subject::Renderer
                },
                Path::new(base),
                Path::new(other),
                exact,
                extra
                    .first()
                    .map(|path| images::Output::Heatmaps(Path::new(path))),
            )
        }
        [cmd, base, other, dir, labels @ ..] if cmd == "gallery" || cmd == "pack-gallery" => {
            images::compare(
                if cmd == "pack-gallery" {
                    Subject::Pack
                } else {
                    Subject::Renderer
                },
                Path::new(base),
                Path::new(other),
                false,
                Some(images::Output::Gallery(
                    Path::new(dir),
                    gallery::Labels::parse(labels)?,
                )),
            )
        }
        [cmd, base, other, reference, roi @ ..] if cmd == "build-stability" && roi.len() <= 1 => {
            images::build_stability(
                Path::new(base),
                Path::new(other),
                Path::new(reference),
                roi.first().map(|r| r.as_os_str()),
            )
        }
        [cmd, subject, reference, roi @ ..]
            if (cmd == "stability" || cmd == "pack-stability") && roi.len() <= 1 =>
        {
            images::stability(
                if cmd == "pack-stability" {
                    Subject::Pack
                } else {
                    Subject::Renderer
                },
                Path::new(subject),
                Path::new(reference),
                roi.first().map(|r| r.as_os_str()),
            )
        }
        [cmd, base, other] if cmd == "timing" || cmd == "pack-timing" => timing::compare(
            if cmd == "pack-timing" {
                Subject::Pack
            } else {
                Subject::Renderer
            },
            Path::new(base),
            Path::new(other),
        ),
        _ => bail!(
            "Usage: forest_compare [--exact] images|pack-images BASE_DIR OTHER_DIR [FRESH_HEATMAP_DIR] | gallery|pack-gallery BASE_DIR OTHER_DIR NEW_DIR [BASE_LABEL OTHER_LABEL] | timing|pack-timing BASE_TRACE.json OTHER_TRACE.json | stability|pack-stability SUBJECT_DIR REFERENCE_DIR [X,Y,W,H] | build-stability BASE_DIR OTHER_DIR REFERENCE_DIR [X,Y,W,H]"
        ),
    }?;
    let mut output = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut output, &comparison)?;
    writeln!(output)?;
    ensure!(
        !exact || comparison["identical"] == true,
        "Exact image comparison failed"
    );
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

fn existing_metadata(path: &Path) -> Result<fs::Metadata> {
    let path = std::path::absolute(path)?;
    ensure!(
        path.components().all(|part| part != Component::ParentDir),
        "No parent traversal: {}",
        path.display()
    );
    for base in path.ancestors().skip(1) {
        ensure!(
            !is_link(
                &fs::symlink_metadata(base)
                    .with_context(|| format!("Inspecting {}", base.display()))?
            ),
            "Linked ancestor: {}",
            base.display()
        );
    }
    let metadata =
        fs::symlink_metadata(&path).with_context(|| format!("Inspecting {}", path.display()))?;
    ensure!(!is_link(&metadata), "Linked path: {}", path.display());
    Ok(metadata)
}

fn regular_file(path: &Path, limit: u64) -> Result<fs::File> {
    let metadata = existing_metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit,
        "Expected a regular file within {limit} bytes: {}",
        path.display()
    );
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options
        .open(path)
        .with_context(|| format!("Opening {}", path.display()))?;
    let opened = file.metadata()?;
    ensure!(
        opened.is_file() && !is_link(&opened) && opened.len() <= limit,
        "Expected a regular file: {}",
        path.display()
    );
    Ok(file)
}

fn read_bytes(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    regular_file(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "File exceeded {limit} bytes: {}",
        path.display()
    );
    Ok(bytes)
}

fn read_json(path: &Path, limit: u64) -> Result<Value> {
    serde_json::from_slice(&read_bytes(path, limit)?)
        .with_context(|| format!("Reading {}", path.display()))
}

fn directory(path: &Path) -> Result<PathBuf> {
    ensure!(
        existing_metadata(path)?.is_dir(),
        "Expected a directory: {}",
        path.display()
    );
    Ok(path.canonicalize()?)
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn digest(value: &Value) -> Result<&str> {
    let value = value.as_str().context("Expected a SHA-256 digest")?;
    ensure!(
        value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit()),
        "Malformed SHA-256 digest"
    );
    Ok(value)
}

fn id(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && local_name(name)
}

fn local_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let device = matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    !device
        && !name.is_empty()
        && !name.ends_with(['.', ' '])
        && name.chars().all(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, v)| b.get(key).is_some_and(|other| close(v, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b))
        }
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .zip(b.as_f64())
            .is_some_and(|(a, b)| (a - b).abs() <= 1e-5),
        _ => a == b,
    }
}

fn look_settings(look: &Value) -> Result<Value> {
    let mut look = look.as_object().context("Missing look settings")?.clone();
    for key in [
        "quality",
        "light",
        "gi",
        "wind",
        "trees",
        "cover",
        "effects",
        "post",
        "reflections",
        "bounces",
        "gi_levels",
        "water",
        "hud",
    ] {
        ensure!(
            look.get(key).is_some_and(|value| !value.is_null()),
            "Missing look field {key}"
        );
    }
    for key in ["trees", "cover", "effects"] {
        digest(&look[key]["sha256"]).with_context(|| format!("Invalid {key} identity"))?;
    }
    if let Some(model) = look.get("boulder").filter(|model| !model.is_null()) {
        digest(&model["sha256"]).context("Invalid boulder identity")?;
    }
    // This hash is implementation evidence, while the cover settings must match.
    look.remove("cover_shader");
    Ok(Value::Object(look))
}

//! Sign only a private staged copy. The catalog commits to every final byte.
mod image;

use super::{path, player};
use crate::{parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use taktvale_pack::{Hash, hash};

// A missing option is intentional. A present null must not turn signing off.
pub(super) fn requested<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
    PathBuf::deserialize(d).map(Some)
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    version: u32,
    tool: PathBuf,
    certificate_thumbprint: String,
    previous_certificate_thumbprint: Option<String>,
    timestamp_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Sign,
    Verify,
}

impl Settings {
    pub(super) fn read(file: &Path) -> Result<Self> {
        ensure!(cfg!(windows), "code signing requires a Windows publisher");
        let mut settings: Self = parse_object(&read_bounded(&path(file)?, 8192)?)
            .map_err(|_| anyhow::anyhow!("invalid code signing settings"))?;
        settings.tool = path(&settings.tool)?;
        settings.validate()?;
        store::regular(&settings.tool)?;
        Ok(settings)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported code signing settings");
        ensure!(
            self.tool.is_absolute()
                && self
                    .tool
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
            "expected an absolute signing tool executable"
        );
        let valid = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
        ensure!(
            valid(&self.certificate_thumbprint),
            "expected a certificate thumbprint"
        );
        if let Some(old) = &self.previous_certificate_thumbprint {
            ensure!(
                valid(old) && !old.eq_ignore_ascii_case(&self.certificate_thumbprint),
                "expected a different previous signing certificate"
            );
        }
        let endpoint = self
            .timestamp_url
            .strip_prefix("https://")
            .unwrap_or_default();
        let host = endpoint.split('/').next().unwrap_or_default();
        ensure!(
            endpoint.len() <= 2048
                && host
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && endpoint
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_/~".contains(&b)),
            "expected an HTTPS timestamp endpoint without credentials or query"
        );
        Ok(())
    }

    fn command(&self, op: Operation, file: &Path) -> Command {
        let mut command = Command::new(&self.tool);
        if let Some(dir) = self.tool.parent() {
            command.current_dir(dir);
        }
        // The thumbprint selects the certificate. Both new digests use SHA-256.
        match op {
            Operation::Sign => {
                command.args([
                    "sign",
                    "/fd",
                    "SHA256",
                    "/tr",
                    &self.timestamp_url,
                    "/td",
                    "SHA256",
                ]);
            }
            Operation::Verify => {
                command.args(["verify", "/pa", "/all", "/tw"]);
            }
        }
        command
            .args(["/sha1", &self.certificate_thumbprint])
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn run(&self, op: Operation, file: &Path) -> Result<()> {
        let status = self
            .command(op, file)
            .status()
            .context("cannot start code signing tool")?;
        // Exit 2 includes a missing timestamp. Do not interpret localized output.
        match status.code() {
            Some(0) => (),
            Some(2) => anyhow::bail!("code signature {op:?} reported warnings (exit 2)"),
            Some(code) => anyhow::bail!("code signature {op:?} failed (exit {code})"),
            None => anyhow::bail!("code signature {op:?} terminated"),
        }
        Ok(())
    }
}

fn receipt(pin: Hash, reused: bool) -> Value {
    json!({"verified":true, "timestamp_required":true, "reused":reused,
           "blake3_256":pin.to_hex().as_str()})
}

pub(super) fn check(settings: &Path, file: &Path) -> Result<Value> {
    let (pin, _) = verified_signature(settings, file)?;
    Ok(json!({"ok":true,"verified":true,"timestamp_required":true,
        "blake3_256":pin.to_hex().as_str()}))
}

pub(super) fn verified_signature(settings: &Path, file: &Path) -> Result<(Hash, String)> {
    let settings = Settings::read(settings)?;
    let file = path(file)?;
    let bytes = read_bounded(&file, player::LIMIT)?;
    image::identity(&bytes, true)?;
    let pin = hash(&bytes);
    drop(bytes);
    settings.run(Operation::Verify, &file)?;
    player::verify(store::regular(&file)?, pin)?;
    Ok((pin, settings.certificate_thumbprint.to_ascii_lowercase()))
}

pub(super) fn preflight(settings: Option<&Settings>, old: &Path, pin: Hash) -> Result<()> {
    if cfg!(windows) {
        let bytes = read_bounded(old, player::LIMIT)?;
        ensure!(hash(&bytes) == pin, "previous player changed");
        check_previous(&bytes, settings.is_some(), || {
            let mut verifier = settings.context("missing signing settings")?.clone();
            if let Some(thumbprint) = verifier.previous_certificate_thumbprint.take() {
                verifier.certificate_thumbprint = thumbprint;
            }
            verifier.run(Operation::Verify, old)
        })?;
    }
    Ok(())
}

fn check_previous(bytes: &[u8], enabled: bool, verify: impl FnOnce() -> Result<()>) -> Result<()> {
    let signed = image::has_certificate(bytes)?;
    ensure!(
        !signed || enabled,
        "previous player was signed; supply code signing settings or build clean"
    );
    ensure!(
        signed || !enabled,
        "previous player was unsigned; build clean to enable code signing"
    );
    if signed {
        image::identity(bytes, true)?;
        verify().context("previous player signature rejected")?;
    }
    Ok(())
}

pub(super) fn finish(
    settings: Option<&Settings>,
    file: &Path,
    build: Hash,
    previous: Option<(PathBuf, Hash)>,
) -> Result<(Hash, Option<Value>)> {
    let Some(settings) = settings else {
        return Ok((build, None));
    };
    let candidate = previous.filter(|_| settings.previous_certificate_thumbprint.is_none());
    let (pin, reused) = sign(file, build, candidate, |op, file| settings.run(op, file))?;
    Ok((pin, Some(receipt(pin, reused))))
}

fn sign(
    file: &Path,
    build: Hash,
    previous: Option<(PathBuf, Hash)>,
    mut run: impl FnMut(Operation, &Path) -> Result<()>,
) -> Result<(Hash, bool)> {
    let unsigned = read_bounded(file, player::LIMIT)?;
    ensure!(
        hash(&unsigned) == build,
        "staged player changed before signing"
    );
    let expected = image::identity(&unsigned, false)?;
    drop(unsigned);
    let mut reused = None;
    if let Some((old, pin)) = previous {
        let bytes = read_bounded(&old, player::LIMIT)?;
        ensure!(hash(&bytes) == pin, "previous player changed");
        if image::identity(&bytes, true)? == expected {
            let mut dest = File::options().write(true).truncate(true).open(file)?;
            dest.write_all(&bytes)?;
            dest.sync_all()?;
            reused = Some(pin);
        }
    }
    if reused.is_none() {
        run(Operation::Sign, file)?;
        File::options().write(true).open(file)?.sync_all()?;
    }
    let bytes = read_bounded(file, player::LIMIT)?;
    ensure!(
        image::identity(&bytes, true)? == expected,
        "signed player does not match build"
    );
    let pin = hash(&bytes);
    ensure!(reused.is_none_or(|old| old == pin), "reused player changed");
    drop(bytes);
    run(Operation::Verify, file)?;
    ensure!(
        hash(&read_bounded(file, player::LIMIT)?) == pin,
        "player changed during signature verification"
    );
    Ok((pin, reused.is_some()))
}

#[cfg(test)]
mod tests;

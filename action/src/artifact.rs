//! The caller chooses the working directory. Only a single generated leaf name is used.

use crate::scenario::{
    Fault, Scenario, decode,
    reduce::{self, Failure, Search},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Write},
};

pub const MAX_BYTES: u64 = 196_608;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Build {
    version: String,
    target: String,
    profile: String,
    compiler: String,
    source: String,
}

fn build() -> Build {
    Build {
        version: env!("CARGO_PKG_VERSION").into(),
        target: env!("ACTION_TARGET").into(),
        profile: env!("ACTION_PROFILE").into(),
        compiler: env!("ACTION_RUSTC").into(),
        source: env!("ACTION_SOURCE").into(),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    version: u8,
    producer: Build,
    original: Scenario,
    reduced: Scenario,
    signature: Failure,
    field: String,
    search: Search,
}

impl Artifact {
    fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&json!(self)).expect("serializable artifact")
    }

    fn validate(&self) -> Result<(), Fault> {
        if self.version != 1 {
            return Err(Fault::new("unsupported_version"));
        }
        if self.field != self.signature.field()
            || !(1..=reduce::MAX_ATTEMPTS).contains(&self.search.limit)
            || self.search.attempts > self.search.limit
            || (self.search.exhausted && self.search.attempts != self.search.limit)
        {
            return Err(Fault::new("invalid_artifact"));
        }
        self.original.validate()?;
        self.reduced.validate()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    api: u8,
    status: String,
    id: String,
    artifact: Artifact,
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn filename(id: &str) -> Result<String, Fault> {
    if !valid_id(id) {
        return Err(Fault::new("invalid_artifact_id"));
    }
    Ok(format!("taktvale-{id}.json"))
}

pub fn prepare(original: Scenario, limit: u32) -> Result<(u8, Value), Fault> {
    let (reduced, signature, search) = reduce::reduce(&original, limit)?;
    let artifact = Artifact {
        version: 1,
        producer: build(),
        original,
        reduced,
        field: signature.field().into(),
        signature,
        search,
    };
    let id = digest(&artifact.bytes());
    Ok((0, json!({"id":id,"artifact":artifact})))
}

pub fn save(id: &str, input: impl std::io::Read) -> Result<(u8, Value), Fault> {
    let file = filename(id)?;
    let report: Report = decode(&crate::read_input(input, MAX_BYTES)?, "invalid_artifact")?;
    if report.api != 1 || report.status != "ok" {
        return Err(Fault::new("invalid_artifact"));
    }
    report.artifact.validate()?;
    let bytes = report.artifact.bytes();
    if report.id != id || digest(&bytes) != id {
        return Err(Fault::new("artifact_mismatch"));
    }
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Fault::input_limit(MAX_BYTES));
    }
    let mut output = File::create_new(&file).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => Fault::new("artifact_exists"),
        _ => Fault::new("storage_denied"),
    })?;
    output
        .write_all(&bytes)
        .and_then(|_| output.sync_all())
        .map_err(|_| Fault::new("storage_write"))?;
    Ok((0, json!({"id":id,"file":file,"bytes":bytes.len()})))
}

pub fn open(file: &str) -> Result<File, Fault> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let handle = options.open(file).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Fault::new("artifact_missing"),
        _ => Fault::new("storage_denied"),
    })?;
    let meta = handle
        .metadata()
        .map_err(|_| Fault::new("storage_denied"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(Fault::new("storage_denied"));
        }
    }
    if !meta.is_file() {
        return Err(Fault::new("storage_denied"));
    }
    Ok(handle)
}

pub fn replay(id: &str, original: bool) -> Result<(u8, Value), Fault> {
    let bytes = crate::read_input(open(&filename(id)?)?, MAX_BYTES)?;
    if digest(&bytes) != id {
        return Err(Fault::new("artifact_mismatch"));
    }
    let artifact: Artifact = decode(&bytes, "invalid_artifact")?;
    artifact.validate()?;
    let case = if original {
        &artifact.original
    } else {
        &artifact.reduced
    };
    let (observed, goals) = reduce::check(case)?;
    let reproduced = observed.as_ref() == Some(&artifact.signature);
    Ok((
        if observed.is_some() { 3 } else { 0 },
        json!({
            "id":id,"case":if original {"original"}else{"reduced"},
            "reproduced":reproduced,"recorded":artifact.signature,"observed":observed,
            "goals":goals,"producer":artifact.producer,"runner":build()
        }),
    ))
}

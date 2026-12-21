use super::{Hash, invalid, io};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"TVCAMP02";
const HEADER: usize = 56;
const SEAL: usize = 32;
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    Head = 1,
    Snapshot = 2,
    Change = 3,
    Transfer = 4,
}
impl Kind {
    fn max(self) -> usize {
        match self {
            Self::Head => 512,
            Self::Snapshot | Self::Transfer => 2 * 1024 * 1024,
            Self::Change => 4096,
        }
    }
    pub(super) fn limit(self) -> u64 {
        (HEADER + self.max() + SEAL) as u64
    }
}
pub(super) struct Frame<T> {
    pub at: u64,
    pub link: Hash,
    pub item: T,
    pub seal: Hash,
}

pub(super) fn json(v: &impl Serialize) -> io::Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| invalid("Settlement serialization failed"))
}
pub(super) fn hash(v: &impl Serialize) -> io::Result<Hash> {
    Ok(Sha256::digest(json(v)?).into())
}
pub(super) fn extend(prev: Hash, v: &impl Serialize) -> io::Result<Hash> {
    Ok(Sha256::new()
        .chain_update(prev)
        .chain_update(json(v)?)
        .finalize()
        .into())
}
pub(super) fn hex(h: Hash) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    for v in h {
        write!(s, "{v:02x}").unwrap();
    }
    s
}
pub(super) fn encode(
    kind: Kind,
    at: u64,
    link: Hash,
    value: &impl Serialize,
) -> io::Result<Vec<u8>> {
    let payload = json(value)?;
    if payload.len() > kind.max() {
        return Err(invalid("Settlement frame too large"));
    }
    let mut out = Vec::with_capacity(HEADER + payload.len() + SEAL);
    out.extend_from_slice(MAGIC);
    out.extend([kind as u8, 0, 0, 0]);
    out.extend(at.to_le_bytes());
    out.extend(link);
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(payload);
    let sum = Sha256::digest(&out);
    out.extend(sum);
    Ok(out)
}
pub(super) fn decode<T: DeserializeOwned + Serialize>(
    kind: Kind,
    bytes: &[u8],
) -> io::Result<Frame<T>> {
    if bytes.starts_with(b"TVCAMP") && bytes.len() >= 8 && &bytes[..8] != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Incompatible settlement version",
        ));
    }
    if bytes.len() < HEADER + SEAL
        || !bytes.starts_with(MAGIC)
        || bytes[8..12] != [kind as u8, 0, 0, 0]
    {
        return Err(invalid("Invalid settlement header"));
    }
    let len = u32::from_le_bytes(bytes[52..56].try_into().unwrap()) as usize;
    if len > kind.max() || bytes.len() != HEADER + len + SEAL {
        return Err(invalid("Invalid settlement frame length"));
    }
    let (data, digest) = bytes.split_at(HEADER + len);
    if Sha256::digest(data)[..] != *digest {
        return Err(invalid("Damaged settlement frame"));
    }
    let item: T =
        serde_json::from_slice(&data[HEADER..]).map_err(|_| invalid("Invalid settlement data"))?;
    if json(&item)? != data[HEADER..] {
        return Err(invalid("Noncanonical settlement data"));
    }
    Ok(Frame {
        at: u64::from_le_bytes(bytes[12..20].try_into().unwrap()),
        link: bytes[20..52].try_into().unwrap(),
        seal: digest.try_into().unwrap(),
        item,
    })
}

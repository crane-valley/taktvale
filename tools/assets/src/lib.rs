//! Validated descriptions, dependency graphs and immutable local payloads.
pub mod cook;
pub mod impact;
pub mod pack;
pub mod range;
#[cfg(feature = "release")]
pub mod release;
pub mod space;
mod store;
pub use store::{Status, Store};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_PAYLOAD: u64 = 4 << 30;
const MAX_DESCRIPTION: usize = 16 * 1024;
const MAX_DOCUMENTS: usize = 4096;
const MAX_DEPENDENCIES: usize = 64;
const MAX_DEPTH: usize = 128;

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    read_file_bounded(store::regular(path)?, limit)
}

fn read_file_bounded(input: fs::File, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        input.metadata()?.len() <= limit as u64,
        "Document exceeds the size limit"
    );
    let mut data = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "Document exceeds the size limit");
    Ok(data)
}

// Serde's struct implementation also accepts positional arrays. The public
// format uses named fields, even for empty settings and nested identities.
fn object<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Named<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Named<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object with named fields")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            map: A,
        ) -> std::result::Result<T, A::Error> {
            T::deserialize(serde::de::value::MapAccessDeserializer::new(map))
        }
    }
    deserializer.deserialize_map(Named(std::marker::PhantomData))
}

fn parse_object<'de, T: Deserialize<'de>>(data: &'de [u8]) -> Result<T> {
    let mut parser = serde_json::Deserializer::from_slice(data);
    let result = object(&mut parser)?;
    parser.end()?;
    Ok(result)
}

fn string_enum<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let tag = String::deserialize(deserializer)?;
    T::deserialize(serde::de::value::StringDeserializer::new(tag))
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    #[serde(deserialize_with = "string_enum")]
    algorithm: Algorithm,
    digest: String,
    bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
enum Algorithm {
    #[serde(rename = "blake3-256")]
    Blake3,
}

impl Identity {
    pub fn new(digest: String, bytes: u64) -> Result<Self> {
        let identity = Self {
            algorithm: Algorithm::Blake3,
            digest,
            bytes,
        };
        identity.validate()?;
        Ok(identity)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.bytes <= MAX_PAYLOAD,
            "source.bytes exceeds the payload limit"
        );
        ensure!(
            self.digest.len() == 64 && self.digest.bytes().all(hex),
            "source.digest must be 64 lowercase hex characters"
        );
        Ok(())
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

fn hex(value: u8) -> bool {
    value.is_ascii_digit() || (b'a'..=b'f').contains(&value)
}

pub fn canonical_uuid(id: &str) -> Result<()> {
    let b = id.as_bytes();
    ensure!(
        b.len() == 36
            && b.iter().enumerate().all(|(i, &c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == b'-'
                } else {
                    hex(c)
                }
            })
            && matches!(b[14], b'1'..=b'8')
            && matches!(b[19], b'8' | b'9' | b'a' | b'b'),
        "Expected a lowercase RFC UUID with version 1–8"
    );
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AssetType {
    Binary,
    Material,
    Mesh,
    Scene,
    Shader,
    Texture,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    flip_v: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "space::present"
    )]
    space: Option<space::Convention>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Description {
    version: u32,
    id: String,
    #[serde(rename = "type", deserialize_with = "string_enum")]
    kind: AssetType,
    #[serde(serialize_with = "serialize_dependencies")]
    dependencies: Vec<String>,
    #[serde(deserialize_with = "object")]
    settings: Settings,
    #[serde(deserialize_with = "object")]
    source: Identity,
}

fn serialize_dependencies<S: Serializer>(
    dependencies: &[String],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    let mut ordered = dependencies.iter().collect::<Vec<_>>();
    ordered.sort_unstable();
    ordered.serialize(serializer)
}

impl Description {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(
            data.len() <= MAX_DESCRIPTION,
            "Description exceeds the size limit"
        );
        let asset: Self = parse_object(data).context("Invalid asset JSON")?;
        asset
            .validate()
            .with_context(|| format!("Asset {}", asset.id))?;
        Ok(asset)
    }

    fn validate(&self) -> Result<()> {
        canonical_uuid(&self.id).context("id")?;
        match self.version {
            1 => ensure!(
                self.settings.space.is_none(),
                "settings.space requires version 2"
            ),
            2 => {
                ensure!(
                    matches!(self.kind, AssetType::Mesh | AssetType::Scene),
                    "Version 2 requires a mesh or scene"
                );
                ensure!(
                    self.settings.scale.is_none(),
                    "Use payload units instead of settings.scale"
                );
                self.settings
                    .space
                    .as_ref()
                    .context("Version 2 requires settings.space")?
                    .validate()?;
            }
            _ => anyhow::bail!("Unsupported description version"),
        }
        ensure!(
            self.dependencies.len() <= MAX_DEPENDENCIES,
            "Too many dependencies"
        );
        let mut seen = BTreeSet::new();
        for (i, id) in self.dependencies.iter().enumerate() {
            canonical_uuid(id).with_context(|| format!("dependencies[{i}]"))?;
            ensure!(seen.insert(id), "Duplicate dependencies[{i}]");
        }
        if let Some(scale) = self.settings.scale {
            ensure!(
                (0.0001..=10_000.).contains(&scale),
                "settings.scale out of range"
            );
        }
        self.source.validate()
    }

    pub fn source(&self) -> &Identity {
        &self.source
    }
}

pub struct Graph {
    root: PathBuf,
    docs: BTreeMap<String, Description>,
}

impl Graph {
    pub fn open(path: &Path) -> Result<Self> {
        let root = store::directory(path)?;
        let mut files = Vec::new();
        for (i, entry) in fs::read_dir(&root)?.enumerate() {
            ensure!(
                i < MAX_DOCUMENTS * 2,
                "Too many description directory entries"
            );
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                ensure!(files.len() < MAX_DOCUMENTS, "Too many descriptions");
                files.push(path);
            }
        }
        files.sort();
        let mut docs = BTreeMap::new();
        for file in files {
            let asset = (|| {
                let data = read_bounded(&file, MAX_DESCRIPTION)?;
                Description::parse(&data)
            })()
            .with_context(|| format!("Read {}", file.display()))?;
            let id = asset.id.clone();
            ensure!(
                docs.insert(id.clone(), asset).is_none(),
                "Conflicting asset ID {id} at {}",
                file.display()
            );
        }
        let mut lengths = BTreeMap::new();
        for (id, asset) in &docs {
            let source = asset.source();
            let (first, expected) = lengths
                .entry(source.digest())
                .or_insert((id, source.bytes()));
            ensure!(
                *expected == source.bytes(),
                "Asset {id} source.bytes {} conflicts with asset {first} source.bytes {expected} for {}",
                source.bytes(),
                source.digest()
            );
        }
        let graph = Self { root, docs };
        graph.visit_roots(graph.docs.keys().map(String::as_str))?;
        Ok(graph)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.docs.keys().map(String::as_str)
    }

    pub fn materialize(
        &self,
        store: &Store,
        cache: &Store,
        root: &str,
    ) -> Result<Vec<CacheItem<'_>>> {
        store::disjoint(store.root(), cache.root())?;
        store::disjoint(&self.root, store.root())?;
        store::disjoint(&self.root, cache.root())?;
        canonical_uuid(root)?;
        let order = self.visit_roots([root])?;
        self.cache_items(order, |source| store.cache(cache, source))
    }

    fn cache_items<'a>(
        &'a self,
        order: Vec<&'a str>,
        mut cache_source: impl FnMut(&Identity) -> Result<(Status, u64)>,
    ) -> Result<Vec<CacheItem<'a>>> {
        let mut items = Vec::with_capacity(order.len());
        let mut verified = BTreeSet::new();
        for id in order {
            let source = self.docs[id].source();
            let (status, transferred_bytes) = if verified.insert(source.digest()) {
                cache_source(source).with_context(|| format!("Asset {id} source"))?
            } else {
                (Status::Existing, 0)
            };
            items.push(CacheItem {
                id,
                source,
                status,
                transferred_bytes,
            });
        }
        Ok(items)
    }

    fn visit_roots<'a, 'id>(
        &'a self,
        ids: impl IntoIterator<Item = &'id str>,
    ) -> Result<Vec<&'a str>> {
        let mut out = Vec::new();
        let mut stack = Vec::new();
        let mut seen = BTreeMap::new();
        for id in ids {
            self.visit(id, &mut seen, &mut stack, &mut out)?;
        }
        Ok(out)
    }

    fn visit<'a>(
        &'a self,
        id: &str,
        seen: &mut BTreeMap<&'a str, usize>,
        stack: &mut Vec<&'a str>,
        out: &mut Vec<&'a str>,
    ) -> Result<usize> {
        if let Some(&depth) = seen.get(id) {
            return Ok(depth);
        }
        if let Some(start) = stack.iter().position(|&parent| parent == id) {
            let chain = stack[start..]
                .iter()
                .copied()
                .chain([id])
                .collect::<Vec<_>>()
                .join(" -> ");
            anyhow::bail!("Dependency cycle {chain}");
        }
        ensure!(stack.len() < MAX_DEPTH, "Dependency depth exceeded at {id}");
        let (id, asset) = self
            .docs
            .get_key_value(id)
            .with_context(|| format!("Missing asset {id}"))?;
        stack.push(id);
        let mut dependencies = asset.dependencies.iter().enumerate().collect::<Vec<_>>();
        dependencies.sort_by_key(|(_, dependency)| *dependency);
        let mut depth = 1;
        for (index, dependency) in dependencies {
            let child = self
                .visit(dependency, seen, stack, out)
                .with_context(|| format!("Asset {id} dependencies[{index}]"))?;
            depth = depth.max(child + 1);
        }
        ensure!(depth <= MAX_DEPTH, "Dependency depth exceeded at {id}");
        stack.pop();
        seen.insert(id, depth);
        out.push(id);
        Ok(depth)
    }
}

#[derive(Serialize)]
pub struct CacheItem<'a> {
    pub id: &'a str,
    pub source: &'a Identity,
    pub status: Status,
    pub transferred_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materialization_verifies_each_payload_once_per_request() -> Result<()> {
        let first = "11111111-1111-4111-8111-111111111111";
        let second = "22222222-2222-4222-8222-222222222222";
        let identity = Identity::new("9".repeat(64), 17)?;
        let description = |id: &str, dependencies: Vec<String>| Description {
            version: 1,
            id: id.into(),
            kind: AssetType::Binary,
            settings: Settings::default(),
            dependencies,
            source: identity.clone(),
        };
        let graph = Graph {
            root: PathBuf::new(),
            docs: BTreeMap::from([
                (first.into(), description(first, vec![])),
                (second.into(), description(second, vec![first.into()])),
            ]),
        };
        let mut verifications = 0;
        for expected in [1, 2] {
            let items = graph.cache_items(graph.visit_roots([second])?, |_| {
                verifications += 1;
                Ok((Status::Existing, 0))
            })?;
            assert_eq!(
                items.iter().map(|item| item.id).collect::<Vec<_>>(),
                [first, second]
            );
            assert_eq!(verifications, expected);
        }
        Ok(())
    }
}

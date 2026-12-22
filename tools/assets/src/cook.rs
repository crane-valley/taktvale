//! Versioned keys for declared, non-shader cook inputs.

use crate::{AssetType, Description, Graph, Identity, canonical_uuid};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt, path::Path};

const DOMAIN: &[u8] = b"TAKTVALE\0COOK\0";
const MAX_TOKEN: usize = 64;

/// The common product contract is portable across hosts. The client contract
/// names the renderer as well as the platform.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(tag = "platform", deny_unknown_fields)]
pub enum Target {
    #[serde(rename = "common")]
    Common { profile: String },
    #[serde(rename = "windows-x64-d3d12")]
    WindowsX64D3D12 { profile: String },
}

impl Target {
    pub(super) fn parts(&self) -> (&'static str, &str) {
        match self {
            Self::Common { profile } => ("common", profile),
            Self::WindowsX64D3D12 { profile } => ("windows-x64-d3d12", profile),
        }
    }
}

/// Semantic role of the derived product. Keying is independent of producing it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Product {
    CommonData,
    Collision,
    Navigation,
    ClientData,
    RenderGeometry,
    RenderMaterial,
    RenderTexture,
}

impl Product {
    pub(super) fn name(self, target: &Target) -> Result<&'static str> {
        Ok(match (self, target) {
            (Self::CommonData, Target::Common { .. }) => "common-data",
            (Self::Collision, Target::Common { .. }) => "collision",
            (Self::Navigation, Target::Common { .. }) => "navigation",
            (Self::ClientData, Target::WindowsX64D3D12 { .. }) => "client-data",
            (Self::RenderGeometry, Target::WindowsX64D3D12 { .. }) => "render-geometry",
            (Self::RenderMaterial, Target::WindowsX64D3D12 { .. }) => "render-material",
            (Self::RenderTexture, Target::WindowsX64D3D12 { .. }) => "render-texture",
            _ => anyhow::bail!("Product role is incompatible with the cook target"),
        })
    }
}

/// Use the identity of an immutable tool build or of a manifest that includes
/// the tool and its relevant runtime components.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub version: String,
    #[serde(deserialize_with = "crate::object")]
    pub build: Identity,
}

/// Both description versions list dependencies as a set. The trusted cook
/// recipe supplies the semantic role of each edge in the selected closure.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyUse {
    pub consumer: String,
    pub dependency: String,
    pub role: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub version: u32,
    #[serde(deserialize_with = "crate::object")]
    pub target: Target,
    #[serde(deserialize_with = "crate::string_enum")]
    pub product: Product,
    pub format_version: u32,
    #[serde(deserialize_with = "crate::object")]
    pub importer: Tool,
    #[serde(deserialize_with = "crate::object")]
    pub cooker: Tool,
    /// Identity of a normalized record of extra switches and inputs. Use a
    /// canonical empty record when there are no recipe-specific options.
    #[serde(deserialize_with = "crate::object")]
    pub configuration: Identity,
    #[serde(deserialize_with = "roles")]
    pub dependencies: Vec<DependencyUse>,
}

fn roles<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<DependencyUse>, D::Error> {
    #[derive(Deserialize)]
    struct Entry(#[serde(deserialize_with = "crate::object")] DependencyUse);
    Ok(Vec::<Entry>::deserialize(deserializer)?
        .into_iter()
        .map(|v| v.0)
        .collect())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CookKey(blake3::Hash);

impl CookKey {
    pub const VERSION: u32 = 1;

    pub fn digest(self) -> [u8; 32] {
        *self.0.as_bytes()
    }
}

impl fmt::Display for CookKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "taktvale-cook-v{}:blake3-256:{}",
            Self::VERSION,
            self.0.to_hex()
        )
    }
}

impl Recipe {
    pub fn open(path: &Path) -> Result<Self> {
        let parent = path.parent().context("Recipe must name a file")?;
        let file =
            crate::store::directory(parent)?.join(path.file_name().context("Missing recipe name")?);
        let data = crate::read_bounded(&file, 1 << 20)?;
        crate::parse_object(&data).context("Invalid cook recipe")
    }
}

impl Graph {
    /// Calculate a key from declared metadata. Verify the actual sources
    /// against their identities before using a cook result.
    pub fn cook_key(&self, root: &str, recipe: &Recipe) -> Result<CookKey> {
        ensure!(
            recipe.version == CookKey::VERSION,
            "Unsupported cook recipe version"
        );
        canonical_uuid(root).context("Cook root UUID")?;
        let mut ids = self.visit_roots([root])?;
        ids.sort_unstable();
        let mut edge_count = 0;
        for &id in &ids {
            let asset = &self.docs[id];
            ensure!(
                !matches!(&asset.kind, AssetType::Shader),
                "Asset {id} has unsupported shader cook inputs. Shader keys require compiler, libraries, stage, entry point, flags, defines and transitive includes"
            );
            edge_count += asset.dependencies.len();
        }

        let (target, profile) = recipe.target.parts();
        token(profile).context("Cook target profile")?;
        let product = recipe.product.name(&recipe.target)?;
        ensure!(
            recipe.format_version > 0,
            "Cook format version must be positive"
        );
        validate_tool(&recipe.importer).context("Importer")?;
        validate_tool(&recipe.cooker).context("Cooker")?;
        recipe
            .configuration
            .validate()
            .context("Cook configuration")?;
        let mut roles = collect_roles(&recipe.dependencies, edge_count)?;

        let mut key = Encoding(blake3::Hasher::new());
        key.0.update(DOMAIN);
        key.u32(CookKey::VERSION);
        key.text(root);
        key.text(target);
        key.text(profile);
        key.text(product);
        key.u32(recipe.format_version);
        key.tool(&recipe.importer);
        key.tool(&recipe.cooker);
        key.identity(&recipe.configuration);
        key.u32(ids.len().try_into()?);

        for id in ids {
            let asset = &self.docs[id];
            key.text(id);
            key.description(asset);
            let mut dependencies = asset
                .dependencies
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            dependencies.sort_unstable();
            key.u32(dependencies.len().try_into()?);
            for dependency in dependencies {
                let role = roles.remove(&(id, dependency)).with_context(|| {
                    format!("Missing cook role for asset {id} dependency {dependency}")
                })?;
                key.text(dependency);
                key.text(role);
            }
        }
        if let Some(((consumer, dependency), _)) = roles.first_key_value() {
            anyhow::bail!("Unexpected cook role for asset {consumer} dependency {dependency}");
        }
        Ok(CookKey(key.0.finalize()))
    }
}

fn collect_roles(
    edges: &[DependencyUse],
    edge_count: usize,
) -> Result<BTreeMap<(&str, &str), &str>> {
    ensure!(
        edges.len() <= edge_count,
        "Too many dependency roles for the cook closure"
    );
    let mut roles = BTreeMap::new();
    for edge in edges {
        canonical_uuid(&edge.consumer).context("Cook dependency consumer UUID")?;
        canonical_uuid(&edge.dependency).context("Cook dependency UUID")?;
        token(&edge.role).with_context(|| {
            format!(
                "Cook role for asset {} dependency {}",
                edge.consumer, edge.dependency
            )
        })?;
        ensure!(
            roles
                .insert(
                    (edge.consumer.as_str(), edge.dependency.as_str()),
                    edge.role.as_str()
                )
                .is_none(),
            "Duplicate cook role for asset {} dependency {}",
            edge.consumer,
            edge.dependency
        );
    }
    Ok(roles)
}

fn validate_tool(tool: &Tool) -> Result<()> {
    token(&tool.version).context("Tool version")?;
    tool.build.validate().context("Tool build")
}

pub(super) fn token(value: &str) -> Result<()> {
    ensure!(
        (1..=MAX_TOKEN).contains(&value.len())
            && value.bytes().all(|b| b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'.' | b'_' | b'-' | b'+')),
        "Expected a 1–64 byte canonical identifier"
    );
    Ok(())
}

struct Encoding(blake3::Hasher);

impl Encoding {
    fn u32(&mut self, value: u32) {
        self.0.update(&[1]);
        self.0.update(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.update(&[2]);
        self.0.update(&value.to_le_bytes());
    }

    fn text(&mut self, value: &str) {
        self.0.update(&[3]);
        self.0.update(
            &u32::try_from(value.len())
                .expect("Bounded key token")
                .to_le_bytes(),
        );
        self.0.update(value.as_bytes());
    }

    fn flag(&mut self, value: bool) {
        self.0.update(&[4, u8::from(value)]);
    }

    fn number(&mut self, value: f64) {
        self.0.update(&[5]);
        self.0.update(&value.to_bits().to_le_bytes());
    }

    fn identity(&mut self, source: &Identity) {
        let algorithm = match &source.algorithm {
            crate::Algorithm::Blake3 => "blake3-256",
        };
        self.text(algorithm);
        self.text(source.digest());
        self.u64(source.bytes());
    }

    fn tool(&mut self, tool: &Tool) {
        self.text(&tool.version);
        self.identity(&tool.build);
    }

    fn description(&mut self, asset: &Description) {
        self.u32(asset.version);
        self.text(match &asset.kind {
            AssetType::Binary => "binary",
            AssetType::Material => "material",
            AssetType::Mesh => "mesh",
            AssetType::Scene => "scene",
            AssetType::Shader => "shader",
            AssetType::Texture => "texture",
        });
        self.identity(asset.source());
        let settings = &asset.settings;
        self.u32(
            u32::from(settings.flip_v.is_some())
                + u32::from(settings.scale.is_some())
                + u32::from(settings.space.is_some()),
        );
        if let Some(flip_v) = settings.flip_v {
            self.text("flip_v");
            self.flag(flip_v);
        }
        if let Some(scale) = settings.scale {
            self.text("scale");
            self.number(scale);
        }
        if let Some(space) = &settings.space {
            self.text("space");
            self.text(&space.producer);
            self.text(&space.exporter);
            for frame in [&space.authored, &space.payload] {
                for axis in frame.axes {
                    self.text(axis.name());
                }
                self.text(frame.front.name());
                for part in frame
                    .metres_per_unit
                    .into_iter()
                    .chain(frame.seconds_per_unit)
                {
                    self.u32(part);
                }
            }
        }
    }
}

//! Resolve a protection preset against the independently trusted profile.
use super::{Compression, Plan};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use taktvale_pack::release::{Policy, Protection};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Preset {
    Signed,
    SignedMods,
    Encrypted,
    EncryptedMods,
    EncryptedPaged,
    EncryptedPagedMods,
}

#[derive(Clone, Copy)]
pub(super) struct Settings {
    pub compression: Compression,
    pub omit_caller_locations: bool,
}

pub(super) fn tag<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    crate::string_enum(d).map(Some)
}

pub(super) fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}

impl Preset {
    fn requirements(self) -> (Protection, bool, Settings) {
        use Preset::*;
        let signed = matches!(self, Signed | SignedMods);
        let mods = matches!(self, SignedMods | EncryptedMods | EncryptedPagedMods);
        let paged = matches!(self, EncryptedPaged | EncryptedPagedMods);
        let protection = if signed {
            Protection::Signed
        } else {
            Protection::Encrypted
        };
        (
            protection,
            mods,
            Settings {
                compression: if paged {
                    Compression::Paged
                } else {
                    Compression::None
                },
                omit_caller_locations: !signed,
            },
        )
    }
}

fn describe(
    preset: Option<Preset>,
    protection: Protection,
    mods: bool,
    settings: Settings,
) -> Value {
    let mode = match protection {
        Protection::Signed => "signed",
        Protection::Encrypted => "encrypted",
    };
    let authority = match (preset.is_some(), mods) {
        (true, true) => "required",
        (true, false) => "forbidden",
        (false, true) => "present",
        (false, false) => "absent",
    };
    json!({"preset":preset,"protection":mode,"mod_authority":authority,
        "compression":settings.compression,"omit_caller_locations":settings.omit_caller_locations})
}

pub(in crate::release) fn presets() -> Vec<Value> {
    use Preset::*;
    [
        Signed,
        SignedMods,
        Encrypted,
        EncryptedMods,
        EncryptedPaged,
        EncryptedPagedMods,
    ]
    .into_iter()
    .map(|name| {
        let (mode, mods, settings) = name.requirements();
        describe(Some(name), mode, mods, settings)
    })
    .collect()
}

impl Settings {
    pub(super) fn resolve(plan: &Plan, policy: Policy) -> Result<Self> {
        let Some(preset) = plan.preset else {
            return Ok(Self {
                compression: plan.compression.unwrap_or_default(),
                omit_caller_locations: plan.omit_caller_locations.unwrap_or_default(),
            });
        };
        let (protection, mods, settings) = preset.requirements();
        ensure!(
            policy.protection == protection,
            "preset requires a different protection mode"
        );
        ensure!(
            policy.mod_publisher.is_some() == mods,
            "preset and mod authority disagree"
        );
        ensure!(
            plan.compression
                .is_none_or(|value| value == settings.compression)
                && plan
                    .omit_caller_locations
                    .is_none_or(|value| value == settings.omit_caller_locations),
            "release plan conflicts with preset"
        );
        Ok(settings)
    }

    pub(super) fn report(self, plan: &Plan, policy: Policy) -> Value {
        let mut out = describe(
            plan.preset,
            policy.protection,
            policy.mod_publisher.is_some(),
            self,
        );
        out["publisher_blake3_256"] = json!(blake3::hash(&policy.publisher).to_hex().as_str());
        out["mod_publisher_blake3_256"] = json!(
            policy
                .mod_publisher
                .map(|key| blake3::hash(&key).to_hex().to_string())
        );
        out["code_signing_requested"] = json!(plan.code_signing.is_some());
        out["symbol_archive_requested"] = json!(plan.symbol_archive.is_some());
        out
    }
}

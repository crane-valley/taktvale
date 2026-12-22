//! Rebuild decisions between two cook plans. Cook keys alone decide, so a
//! truncated list of reasons can never hide a rebuild.

use crate::{
    Description, Graph,
    cook::{CookKey, Recipe, token},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const PLAN_VERSION: u32 = 1;
const MAX_PLAN: usize = 1 << 20;
const MAX_PRODUCTS: usize = 128;
const MAX_REASONS: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    #[serde(deserialize_with = "slots")]
    products: Vec<Slot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    name: String,
    root: String,
    #[serde(deserialize_with = "crate::object")]
    recipe: Recipe,
}

fn slots<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<Slot>, D::Error> {
    #[derive(Deserialize)]
    struct Entry(#[serde(deserialize_with = "crate::object")] Slot);
    Ok(Vec::<Entry>::deserialize(deserializer)?
        .into_iter()
        .map(|entry| entry.0)
        .collect())
}

impl Plan {
    fn open(path: &Path) -> Result<Self> {
        let parent = path.parent().context("Plan must name a file")?;
        let file =
            crate::store::directory(parent)?.join(path.file_name().context("Missing plan name")?);
        let data = crate::read_bounded(&file, MAX_PLAN)?;
        let plan: Self = crate::parse_object(&data).context("Invalid cook plan")?;
        ensure!(
            plan.version == PLAN_VERSION,
            "Unsupported cook plan version"
        );
        ensure!(
            plan.products.len() <= MAX_PRODUCTS,
            "Too many products in the cook plan"
        );
        Ok(plan)
    }
}

struct Selection<'g> {
    graph: &'g Graph,
    root: String,
    recipe: Recipe,
    key: CookKey,
}

impl Selection<'_> {
    fn closure(&self) -> Result<BTreeMap<&str, &Description>> {
        let ids = self.graph.visit_roots([self.root.as_str()])?;
        Ok(ids
            .into_iter()
            .map(|id| (id, &self.graph.docs[id]))
            .collect())
    }

    // Graph::cook_key accepted this recipe, so its roles name exactly the
    // edges of the closure.
    fn roles(&self) -> BTreeMap<(&str, &str), &str> {
        self.recipe
            .dependencies
            .iter()
            .map(|edge| {
                (
                    (edge.consumer.as_str(), edge.dependency.as_str()),
                    edge.role.as_str(),
                )
            })
            .collect()
    }
}

fn select<'g>(graph: &'g Graph, path: &Path) -> Result<BTreeMap<String, Selection<'g>>> {
    let mut selections = BTreeMap::new();
    for (index, slot) in Plan::open(path)?.products.into_iter().enumerate() {
        let Slot { name, root, recipe } = slot;
        token(&name).with_context(|| format!("products[{index}].name"))?;
        let key = graph
            .cook_key(&root, &recipe)
            .with_context(|| format!("Product {name}"))?;
        let selection = Selection {
            graph,
            root,
            recipe,
            key,
        };
        ensure!(
            selections.insert(name.clone(), selection).is_none(),
            "Duplicate product name {name}"
        );
    }
    Ok(selections)
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Reason<'a> {
    ProductAdded {
        root: &'a str,
    },
    ProductRemoved {
        root: &'a str,
    },
    RootChanged {
        before: &'a str,
        after: &'a str,
    },
    RecipeChanged {
        field: &'static str,
        before: Value,
        after: Value,
    },
    AssetChanged {
        asset: &'a str,
        field: &'static str,
        before: Value,
        after: Value,
    },
    DependencyAdded {
        consumer: &'a str,
        dependency: &'a str,
        role: &'a str,
    },
    DependencyRemoved {
        consumer: &'a str,
        dependency: &'a str,
        role: &'a str,
    },
    DependencyRoleChanged {
        consumer: &'a str,
        dependency: &'a str,
        before: &'a str,
        after: &'a str,
    },
    AssetAdded {
        asset: &'a str,
    },
    AssetRemoved {
        asset: &'a str,
    },
}

#[derive(Default)]
struct Reasons<'a> {
    listed: Vec<Reason<'a>>,
    omitted: usize,
}

impl<'a> Reasons<'a> {
    fn push(&mut self, reason: Reason<'a>) {
        if self.listed.len() < MAX_REASONS {
            self.listed.push(reason);
        } else {
            self.omitted += 1;
        }
    }
}

/// Compare the products of two plans by name, using declared metadata only.
/// An unchanged key still requires verification of the cached product.
pub fn analyze(
    old_graph: &Graph,
    old_plan: &Path,
    new_graph: &Graph,
    new_plan: &Path,
) -> Result<Value> {
    let before =
        select(old_graph, old_plan).with_context(|| format!("Old plan {}", old_plan.display()))?;
    let after =
        select(new_graph, new_plan).with_context(|| format!("New plan {}", new_plan.display()))?;
    let names = before.keys().chain(after.keys()).collect::<BTreeSet<_>>();

    let mut rebuild = Vec::new();
    let mut products = Vec::with_capacity(names.len());
    for name in names {
        let (old, new) = (before.get(name), after.get(name));
        let mut reasons = Reasons::default();
        let status = match (old, new) {
            (Some(old), Some(new)) if old.key == new.key => "unchanged",
            (Some(old), Some(new)) => {
                explain(old, new, &mut reasons)?;
                "changed"
            }
            (None, Some(new)) => {
                reasons.push(Reason::ProductAdded { root: &new.root });
                "added"
            }
            (Some(old), None) => {
                reasons.push(Reason::ProductRemoved { root: &old.root });
                "removed"
            }
            (None, None) => unreachable!("Product names come from the plans"),
        };
        if matches!(status, "added" | "changed") {
            rebuild.push(name);
        }
        products.push(json!({
            "name": name,
            "status": status,
            "before": old.map(|selection| selection.key.to_string()),
            "after": new.map(|selection| selection.key.to_string()),
            "reasons": reasons.listed,
            "reasons_omitted": reasons.omitted,
        }));
    }
    Ok(json!({
        "ok": true,
        "version": 1,
        "payloads_verified": false,
        "rebuild": rebuild,
        "products": products,
    }))
}

// Assets entering or leaving the closure follow from a root or edge change.
// They come last so that truncation drops consequences before causes.
fn explain<'a>(
    old: &'a Selection<'_>,
    new: &'a Selection<'_>,
    reasons: &mut Reasons<'a>,
) -> Result<()> {
    if old.root != new.root {
        reasons.push(Reason::RootChanged {
            before: &old.root,
            after: &new.root,
        });
    }
    for (field, before, after) in changed(recipe_fields(&old.recipe)?, recipe_fields(&new.recipe)?)
    {
        reasons.push(Reason::RecipeChanged {
            field,
            before,
            after,
        });
    }

    let old_assets = old.closure()?;
    let new_assets = new.closure()?;
    for (&asset, old_asset) in &old_assets {
        let Some(new_asset) = new_assets.get(asset) else {
            continue;
        };
        for (field, before, after) in changed(asset_fields(old_asset), asset_fields(new_asset)) {
            reasons.push(Reason::AssetChanged {
                asset,
                field,
                before,
                after,
            });
        }
    }

    let old_roles = old.roles();
    let new_roles = new.roles();
    let edges = old_roles
        .keys()
        .chain(new_roles.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    for edge in edges {
        let (consumer, dependency) = edge;
        // An added or removed asset already implies its own outgoing edges.
        if !old_assets.contains_key(consumer) || !new_assets.contains_key(consumer) {
            continue;
        }
        let reason = match (old_roles.get(&edge), new_roles.get(&edge)) {
            (Some(&before), Some(&after)) if before != after => Reason::DependencyRoleChanged {
                consumer,
                dependency,
                before,
                after,
            },
            (None, Some(&role)) => Reason::DependencyAdded {
                consumer,
                dependency,
                role,
            },
            (Some(&role), None) => Reason::DependencyRemoved {
                consumer,
                dependency,
                role,
            },
            _ => continue,
        };
        reasons.push(reason);
    }

    for &asset in new_assets.keys() {
        if !old_assets.contains_key(asset) {
            reasons.push(Reason::AssetAdded { asset });
        }
    }
    for &asset in old_assets.keys() {
        if !new_assets.contains_key(asset) {
            reasons.push(Reason::AssetRemoved { asset });
        }
    }
    Ok(())
}

type Field = (&'static str, Value);

fn changed<const N: usize>(
    before: [Field; N],
    after: [Field; N],
) -> impl Iterator<Item = (&'static str, Value, Value)> {
    before
        .into_iter()
        .zip(after)
        .filter(|((_, before), (_, after))| before != after)
        .map(|((field, before), (_, after))| (field, before, after))
}

fn recipe_fields(recipe: &Recipe) -> Result<[Field; 9]> {
    let (platform, profile) = recipe.target.parts();
    Ok([
        ("target.platform", json!(platform)),
        ("target.profile", json!(profile)),
        ("product", json!(recipe.product.name(&recipe.target)?)),
        ("format_version", json!(recipe.format_version)),
        ("importer.version", json!(recipe.importer.version)),
        ("importer.build", json!(recipe.importer.build)),
        ("cooker.version", json!(recipe.cooker.version)),
        ("cooker.build", json!(recipe.cooker.build)),
        ("configuration", json!(recipe.configuration)),
    ])
}

fn asset_fields(asset: &Description) -> [Field; 6] {
    [
        ("version", json!(asset.version)),
        ("type", json!(asset.kind)),
        ("source", json!(asset.source)),
        ("settings.scale", json!(asset.settings.scale)),
        ("settings.flip_v", json!(asset.settings.flip_v)),
        ("settings.space", json!(asset.settings.space)),
    ]
}

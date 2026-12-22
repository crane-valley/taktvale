# Cook impact analysis

`cook-impact` compares two sets of asset descriptions and cook plans, then
lists new products and products whose cook keys differ. It validates metadata
without opening a payload store or changing any cached products.

```
taktvale-assets cook-impact OLD_DESCRIPTIONS OLD_PLAN NEW_DESCRIPTIONS NEW_PLAN
```

All four arguments are absolute paths. The Rust API is
`impact::analyze(&old_graph, old_plan, &new_graph, new_plan)`, where both
graphs come from `Graph::open`.

## Plan format

A plan names the products to cook from one description directory. Each entry
has a stable name, a root asset and a complete inline recipe, as defined by
the [cook key contract](COOK-KEY.md).

```json
{
  "version": 1,
  "products": [
    {
      "name": "bridge.collision",
      "root": "11111111-1111-4111-8111-111111111111",
      "recipe": {
        "version": 1,
        "target": {"platform": "common", "profile": "collision-v1"},
        "product": "collision",
        "format_version": 1,
        "importer": {
          "version": "1.2",
          "build": {"algorithm": "blake3-256", "digest": "<64 hex characters>", "bytes": 1024}
        },
        "cooker": {
          "version": "2.3",
          "build": {"algorithm": "blake3-256", "digest": "<64 hex characters>", "bytes": 2048}
        },
        "configuration": {"algorithm": "blake3-256", "digest": "<64 hex characters>", "bytes": 2},
        "dependencies": [
          {
            "consumer": "11111111-1111-4111-8111-111111111111",
            "dependency": "22222222-2222-4222-8222-222222222222",
            "role": "geometry"
          }
        ]
      }
    }
  ]
}
```

Replace the digest placeholders with real lowercase digests. Unknown fields,
duplicate fields and positional arrays in place of objects are errors.

The name identifies a product across the two plans. Its root and recipe may
both change while the name stays the same. Renaming a product reports the old
name as removed and the new name as added, even when the two keys are equal.
A plan with an empty `products` array is valid. Use it as the old plan to
list everything as added.

## Result

The command prints one JSON object. The keys below are shortened.

```json
{
  "ok": true,
  "version": 1,
  "payloads_verified": false,
  "rebuild": ["bridge.collision"],
  "products": [
    {
      "name": "bridge.collision",
      "status": "changed",
      "before": "taktvale-cook-v1:blake3-256:<old>",
      "after": "taktvale-cook-v1:blake3-256:<new>",
      "reasons": [
        {
          "kind": "asset_changed",
          "asset": "22222222-2222-4222-8222-222222222222",
          "field": "settings.scale",
          "before": null,
          "after": 2.0
        }
      ],
      "reasons_omitted": 0
    }
  ]
}
```

`products` covers every name in either plan. Both `products` and `rebuild`
are sorted by name.

| Status | Meaning | In `rebuild` |
| --- | --- | --- |
| `added` | Only the new plan has the name. `before` is null. | Yes |
| `changed` | The keys differ. | Yes |
| `unchanged` | The keys are equal. Verify the cached product before reusing it. | No |
| `removed` | Only the old plan has the name. `after` is null. Nothing is deleted. | No |

A successful analysis exits with status 0 whether or not anything needs a
rebuild. Any invalid input produces `"ok": false`, a nonzero exit status and
no partial result. Both plans are validated in full, including products that
the other plan does not contain.

## Reasons

Each reason has a `kind`. Reasons appear in the order of this table.

| Kind | Fields |
| --- | --- |
| `product_added`, `product_removed` | `root` |
| `root_changed` | `before`, `after` |
| `recipe_changed` | `field`, `before`, `after` |
| `asset_changed` | `asset`, `field`, `before`, `after` |
| `dependency_added`, `dependency_removed` | `consumer`, `dependency`, `role` |
| `dependency_role_changed` | `consumer`, `dependency`, `before`, `after` |
| `asset_added`, `asset_removed` | `asset` |

The dependency kinds share one sequence, sorted by consumer and then by
dependency. Asset reasons are sorted by UUID, with all `asset_added` entries
before `asset_removed`.

Recipe fields are `target.platform`, `target.profile`, `product`,
`format_version`, `importer.version`, `importer.build`, `cooker.version`,
`cooker.build` and `configuration`. Asset fields are `version`, `type`, `source`,
`settings.scale`, `settings.flip_v` and `settings.space`. The [space
declaration](SPACE.md) appears as a single named object. A null setting
in the report means the description omits it.

`asset_added` and `asset_removed` describe membership in the product's
dependency closure. The asset may exist in both description directories.
The outgoing edges of such an asset are not listed separately.

Each changed field of an asset appears once per affected product, even if
multiple dependency paths reach that asset. The report omits the paths.

Each product lists at most 32 reasons. `reasons_omitted` counts the rest.
Changes to the root, recipe, assets and edges come before closure membership,
so membership entries are the first to be omitted. The limit never affects
`status` or `rebuild`, because the keys are compared before any reasons are
collected.

## What counts as a change

`Graph::cook_key` is the only authority for the decision. These differences
leave a key unchanged.

- Description file names and JSON formatting
- The order of products, dependencies and dependency roles
- Equivalent settings, such as a scale of `1` and `1.0`, or a null setting
  and an omitted one
- Assets outside the product's dependency closure

An explicit setting differs from an omitted one, even if a cooker would treat
them alike. A change to a shared input affects every product whose closure
contains it. Products with separate roots, such as common and client
variants, are otherwise independent.

## Why decisions use metadata only

A cook key depends on declared source identities, settings, edges
and the recipe. Comparing declarations needs no access to the source store or
the cache. Keep the following limits in mind.

- `payloads_verified` is always false. If a source file changed but its
  description did not, the analysis cannot see the change.
- An equal key does not show that a cached product exists or is intact.
  Verify it independently before reuse.
- Tool and configuration identities are taken as given. The caller must
  update them when the tools or options change.
- One analyzer build computes the keys on both sides. The analysis does not
  compare against keys recorded by an earlier run.

## Limits

- A plan is one UTF-8 JSON object of at most 1 MiB with at most 128 products.
- A product name is unique within its plan and has 1 to 64 bytes from
  `[a-z0-9._+-]`.
- Plan and description paths follow the existing rules for absolute paths and
  links.
- Every dependency edge in a product's closure needs exactly one role in its
  recipe. Shared edges are repeated for each product, so the 1 MiB plan limit
  also bounds the total number of edges.
- A shader anywhere in a selected closure fails the analysis, as it does for
  `cook-key`.
- Description directories keep the limits enforced by `Graph::open`,
  including its rejection of cycles and missing dependencies.

See [the tests](tests/impact.rs) for exact reports and rejected inputs.

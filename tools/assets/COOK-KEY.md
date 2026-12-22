# Local cook key trial

The Rust API is `Graph::cook_key(root, &recipe)`. It derives an identifier
from the declared asset graph and an explicit recipe. The caller supplies
verified tool-build and configuration identities and verifies the payloads
before consuming any cached product. The key does not establish a payload
match or publish a product.

## Version 1

The preimage starts with the literal bytes `TAKTVALE\0COOK\0`. The rest
uses these tags and payloads, in little-endian order.

| Tag | Value |
| --- | --- |
| 1 | Unsigned 32-bit integer |
| 2 | Unsigned 64-bit integer |
| 3 | Unsigned 32-bit UTF-8 byte count followed by exactly those bytes |
| 4 | Boolean, one byte, 0 or 1 |
| 5 | IEEE 754 binary64 bits |

The header encodes the key version, root UUID, target, profile, product role,
derived format version, importer, cooker and configuration identity. The
targets are `common` and `windows-x64-d3d12`. Each tool contributes a version
and the identity of its executable or a manifest covering its relevant
runtime components. Each identity contributes the algorithm, lowercase
digest and byte length. The configuration identifies a canonical record of
any additional switches or inputs. For no switches, supply a canonical
empty record, for example an agreed UTF-8 `{}` with no newline.

The header ends with the number of assets in the closure. For each asset
in ascending UUID order, the key encodes the canonical UUID, description
version, type, source identity, settings and immediate dependency edges.
Settings include their count and appear by field name. Scale uses its
validated binary64 value. Omit `flip_v` and `scale` when missing or null.
Keep explicit values, even false and a scale of one. Cookers may establish semantic defaults in a future key version.

A [version 2 description](SPACE.md) includes `space`. Encode its name,
then `producer` and `exporter` as text, followed by `authored` and `payload`
in that order. For each frame encode the three signed axes in array order
and `front` as four text fields. Append the numerator and denominator
of `metres_per_unit`, followed by those of `seconds_per_unit`, as four
tagged u32 values. There are no nested field names in this fixed sequence.
The existing description version tag separates this extension from the
original settings. Recipe and cook key versions remain at 1.

Edges include their count and appear in ascending dependency UUID order.
Each carries the dependency UUID and its role from the recipe. Require one
role for every edge and reject extra or duplicate entries. Renaming or
reformatting a description preserves the key. Changing a logical UUID,
source bytes, a role or the selected target changes the input stream.
Both the root and dependency UUIDs participate, so byte-identical assets with
different logical identities do not implicitly share a product.

Use separate roots for common and client products. Neither description
version assigns edges to targets. The trial includes the full closure
and leaves unrelated valid graphs outside the key. Declare shader assets
with type `shader`. A shader anywhere in the selected closure fails key
derivation. A future shader recipe needs stage,
entry point, defines, compiler and library identities, flags and exact
transitive include identities.

The display text is `taktvale-cook-v1:blake3-256:<64 lowercase hex characters>`.
The output bytes of a future cooker require their own identity.

## Command contract

Run `taktvale-assets cook-key DESCRIPTIONS UUID RECIPE` with absolute
paths to the description directory and the UTF-8 recipe file. The file
is one JSON object of at most 1 MiB. All fields in the
[working example](README.md#derive-a-cook-key) are required.
`version` must be 1. `format_version` must be a positive u32.
Use 1 to 64 bytes from `[a-z0-9._+-]` for each tool version, target
profile and dependency role.

| Target platform | Allowed products |
| --- | --- |
| `common` | `common-data`, `collision`, `navigation` |
| `windows-x64-d3d12` | `client-data`, `render-geometry`, `render-material`, `render-texture` |

There is no inferred filtering of texture or other dependencies for
a server. Select a root whose complete dependency set belongs there.
The CLI does not read the source store when deriving a key.
See [the tests](tests/cook.rs) for the fixed key vector and changes
that must invalidate it.

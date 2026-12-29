# Plan asset groups

Use `plan-groups` when a project owns stable product IDs across a single
inventory. It writes private [pack lists](../formats/pack/README.md)
and an assignment record. The release builder can use that directory
directly. Manual groups are still valid. In particular, a project that
repeats local IDs in different groups must either keep the manual lists
or define a unique inventory and update its loader.

## Plan and publish

Use absolute local paths and a trusted publisher directory. Build
`taktvale-assets` with `release`. The planner reads only metadata and the
public profile. It needs no signing seed, content key or source bytes.

1. Make `LIST` in the existing `build-pack` input format with at most
   4,096 products in 4 MiB. Use one target and a unique nonzero numeric
   ID per product. Include every dependency. Read the cooked identities
   from the store. A product cannot be split between groups.
2. Make `RULES` for the same game and target. Set the maximum **sealed**
   group size in bytes. The optional arrays declare minimum expected
   edit frequencies. Each hint must name a distinct product in the list.
   Choose the budget for the game's delivery and storage constraints.
   The numbers below are an example. When moving from manual lists,
   set `reserve_through` to the largest group ID ever allocated, including
   retired groups. The first new ID is larger than this number. The default
   is zero. Later plans retain the high-water mark without the option.
3. On the first run keep the new directory. On subsequent runs always
   supply the previous published assignment, even if a group went away.
   Use a higher revision. Review all changed group memberships before
   packaging. Preserve product identity when updating the game.

```json
{
  "version": 1, "game": 41, "target": 3,
  "max_group_bytes": 8388608, "reserve_through": 20,
  "frequent": [7], "occasional": [11, 12]
}
```

```text
taktvale-assets plan-groups PROFILE LIST RULES FIRST_DIRECTORY
taktvale-assets plan-groups NEXT_PROFILE UPDATED_LIST RULES --previous FIRST_DIRECTORY NEXT_DIRECTORY
```

The command creates a new directory containing `assignment.json` and a
`group-xxxxxxxx.json` list for each group. Keep those private. Preserve
the record and all lists together. Review the printed assignment and
supply the **absolute directory path** as the value of `groups` in the
[release plan](release-updates.md#publish) in place of the manual array.
Use the same profile. The release builder checks the record, exact file
inventory, list digests, target, game, revision, protection mode,
dependency graphs, memberships and sizes before compiling. It pins the
validated list bytes across compilation. Use a separate directory
for the release output. Placing it inside the assignment is an error.

The planner reads no payloads. Its `sealed_bytes` is exact for raw packs
and a conservative ceiling with [optional compression](pack-compression.md).
Keep the same assignment when switching codecs. A lucky compression
ratio cannot make an oversized dependency component fit the policy.

Each group's `history` contains pairs of product ID and recent edit bits.
Use the current mapping to address each product by **group and product
ID**. A runtime with fixed group IDs needs an explicit migration before
moving a product. The planner never changes the game or installs a
runtime mapping. Check [depot assignments](depot-builds.md) when a group
is added or retired. Never recycle a product ID for unrelated content.

The record is trusted publisher input. A digest catches accidental list
changes and cannot authenticate the entire planning directory. Keep the
last successful assignment with its version. Losing it, resetting the
history or using an older copy can reassign IDs. `same_lists` compares
canonical list bytes and `removed` lists retired groups.
`objects_verified: false` means that no cooked bytes were read here.
Only `package-release` verifies the source or the authenticated reusable
group and reports which sealed files it reused.

## Placement rules

- Follow dependencies in both directions. All members of a connected
  component must stay together because each pack resolves dependencies
  locally. Reject duplicate IDs or links, cycles, invalid leaves, missing
  inputs and components that cannot fit. A global inventory can exceed
  the per-pack 4 GiB aligned data limit if its components fit separately.
- Compare each product with its last planned version, including metadata,
  content identity and sorted dependencies. Keep one bit for each of the
  last eight transitions, newest in the least significant bit. A new
  product starts with zero history. No edits means stable, one or two
  means occasional and three or more means frequent. Use the highest
  observed or declared frequency in the component. These thresholds
  provide a starting policy. Tune the hints against release history.
- Keep an intact, unedited group that still fits at the highest current
  frequency among its components. Aging history or revising hints alone
  will not force a rewrite. When a group must change, split components
  by frequency, giving unchanged components priority for their old ID.
  Within that priority prefer the previous frequency. A component
  spanning different previous groups needs a new placement.
  Place remaining components largest first, choosing the tightest fit
  and then the lowest group ID. Preserve untouched lists while room
  remains for new groups. At the 1,024-group limit, use compatible
  spare space even in an unchanged group or reject the plan.
- Allocate new group IDs above `allocated_through`, including after
  removal. Reject counter exhaustion. Placement is greedy. If it fails,
  inspect the largest connected components, change the budget or use
  manually reviewed groups. No optimality guarantee applies.
- Include 64-byte alignment, directory rows, dependency links,
  per-product page hashes, the footer, signed header and any page
  authentication tags. The budget excludes the player, catalog,
  notices and local staging space. It does not predict transfer bytes.

The public [protected rehearsal](protected-crossing.md) exercises
planning on the same cooked objects with unique inventory IDs. It
checks that an isolated camera edit leaves the mission and sound list
unchanged. The player continues to use its fixed group-local IDs.
The [release tests](../tools/assets/tests/release/grouping.rs) publish
generated lists, compare the planned and actual sealed file sizes,
and verify an incremental installation.

# Compound collision

Bind a model's physics shapes to bones, load a pose, then trace a shot or
walk a character through the space between the legs. The same Rust library
runs without meshes, an editor or a GPU. [Bellback rules 2](../../docs/bellback-collision.md)
use this library for host-side player movement. Weapons still sample their
authored attack paths. The example below exercises more shapes and channels
than the live encounter.

- [Asset and runtime contract](DESIGN.md)
- [Binary cooking, runtime tables and measurements](COOK.md)
- [Ashwing physics asset](examples/ashwing.physics.json) with 11 bodies, 20 shapes and 10 joints
- [Bellback replay diagnostic](../../tools/collision-lab/README.md)

## Try it

Run the following from `physics/compound` with the repository's pinned
Rust toolchain. Use a new output path for each preview. Shell redirection
can replace an existing file.

```sh
cargo run --locked -- validate examples/ashwing.physics.json
cargo run --locked -- cook examples/ashwing.physics.json ashwing.tvcp
cargo run --locked -- inspect ashwing.tvcp examples/standing.json
cargo run --locked -- inspect examples/ashwing.physics.json examples/standing.json
cargo run --locked -- inspect examples/ashwing.physics.json examples/whip.json
cargo run --locked -- preview examples/ashwing.physics.json examples/lowered.json > lowered.html
```

Use a new destination for `cook`. The action host and Bellback player cook their
embedded rigs during the build. Validation, inspection and preview accept
both JSON and TVCP physics assets. Requests remain JSON.

The installed binary is `taktvale-compound`. Each command takes local regular
files up to 128 KiB. Success writes a JSON document or a self-contained HTML
page to stdout. Errors write JSON to stderr and exit nonzero. The built-in
HTML view draws orthographic projections from the inspected geometry and
the actual travel result. Hover a shape for its name and bone. The page
makes no network requests. It needs at least one walk.

| Try | What to check |
| --- | --- |
| [Standing](examples/standing.json) | Choose Under Belly or Between Legs. A 1.75 m capsule can move across the open gap. Into Leg stops at the left front foot. Into Mouth stops at the snout. |
| [Lowered](examples/lowered.json) | Under Pressure starts in the abdomen and exits to the side. No Escape has only 0.125 m of room to recover. The horn is broken and the tail tip is inactive. |
| Wing, arrow and cloak | The three probes follow the same path through the wing membrane. Movement passes, the damage channel blocks and cloth overlaps. |
| Ridge shot | A 4,096 m line crosses 65 regions. The muzzle blocks before the brow even though both belong to the head. |
| [Tail sweep](examples/whip.json) | Compare the static `query` to `crossings`. Neither sampled pose touches the target. The tip crosses it between poses. A second target is beyond the sweep. |

## Edit an asset

Keep IDs stable while changing dimensions or rig placement. Make a copy of
the asset, change one property, run `validate`, then compare `inspect` on the
same requests. For example, change `wing-right-web.channels.movement` from
the implicit `ignore` to `block`. In the standing request only the traveler
probe through that wing should gain a blocking contact.

Each body references a single bone. Use several shapes on the same body
for a rigid limb. Use a new body at a moving joint. Shape offsets and
quaternions are local to the bone. One head can own both the snout and brow
as separate shapes sharing a damage tag. A detached part can disable many
shapes at once. The character controller always uses a positive radius.

The following shape is a short capsule across the local X axis. The offset
places the capsule centre relative to the bone origin. The enclosing
asset defines the material and part.

```json
{
  "id": "chin",
  "part": "head",
  "material": "hide",
  "center": [0, -1520, 2770],
  "rotation": [0, 0, 1, 1],
  "geometry": {"kind":"capsule", "radius":1160, "half_length":1170},
  "channels": {"movement":"block", "damage":"block", "cloth":"block"}
}
```

## Use the library

```rust
use taktvale_compound::{Channel, Pose, Ray, Rig, World};

fn first_part(bytes: &[u8], pose: &Pose) -> Result<Option<String>, String> {
    let rig = Rig::read(bytes)?;
    let mut world = World::default();
    world.place("guardian", &rig, pose)?;
    let ray = Ray {
        channel: Channel::Damage,
        from: [0, 10240, 40960],
        to: [0, 10240, 0],
    };
    let trace = world.trace(ray)?;
    Ok(trace.first_block.map(|i| trace.hits[i].part.clone()))
}
```

Call `World::place` again to move or replace the same instance. A failed
placement keeps the previous pose intact. Use `World::remove` when streaming
an instance out. Multiple instances may reference one compiled rig.

## Verify

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

Run the [anchor comparison](../../tools/collision-lab/README.md#compare-world-placements)
to move recorded poses and recovery trials across the address range.

The tests cover model bindings, malformed input, damaged parts, translated
scenarios near both world limits, closed region seams, eight-cell duplication,
hit ordering, fast travel, diagonal rays, inter-pose movement and blocked escape.
An axis-aligned box oracle checks 845 swept configurations. The generic sweep
and the ray implementation are compared on 2,400 repeatable short segments.
These are finite checks. They do not prove all contact cases.

# Checked combat comparison

The [Crossfire arena](../action/src/lib.rs) and the [Rattle reference](../rules/combat/src/lib.rt) agree on **102,544 ticks in 7,848 stationary encounters**. Each tick compares the admitted actions, individual hits, deaths and next combat state. In Crossfire tick 3, player 1 receives a lethal hit and still deals damage in the second window. Comparing only the final HP would miss changes in this ordering.

## What the proof covers

Two players in slots 0 and 1 stand on opposite sides of one adjacent enemy in slot 2. All start at generation 1. Players can wait, attack or dodge. The enemy attacks when idle with a living target. Player wind-up is one tick. Enemy wind-up `w` ranges from 1 through 8.

The total Rattle function `step` returns the [AnTT transition](../rules/combat/specs/Lib.antt) for any input state and request bytes when `1 ≤ w ≤ 8`. The test adapter restricts requests to 0–2. The specification computes all hits from the same starting state before applying damage. Checked helper contracts include the following properties.

- Attack age advances at most to `w + 2`. Zero denotes idle.
- An admitted dodge and an active dodge each suppress incoming damage.
- A remembered target cannot be hit again through age `w + 1`. The contact function selects window 1 at age `w + 2` even for a remembered target. Life and dodge checks still apply.
- Damage per hit is at most three. HP subtraction clamps at zero and cannot increase HP.

The enemy remembers each target separately across the two ticks of window 0. A player always connects at age 1 against a living enemy because it never dodges or moves away. The reference can therefore skip age 2 for that attacker without storing a player hit list.

The proof establishes a single transition. The [test transport](../tests/combat/src/main.rt) uses an unconfined loop. Serialization, death flags, the multi-tick driver and the Rust implementation are tested empirically. The comparison excludes movement, slot reuse, other party sizes, invalid command rejection by the arena, overflow at the tick limit and persistence. The [Room history proof](io-history.md) is separate.

## Deterministic corpus

For each wind-up the [native test](../action/src/tests/combat.rs) runs the following groups in order. Each case starts with a fresh arena. The test submits requests only for ready players and reverses their submission order on even ticks. Rattle applies its own readiness checks.

| Cases per wind-up | Ticks each | Inputs |
| ---: | ---: | --- |
| 1 | 6 | [Crossfire](../action/examples/crossfire.json) requests with the selected enemy wind-up |
| 729 | 12 | All assignments of six ternary requests for the two players over ticks `w - 1` through `w + 1`. Wait before, attack afterward. Initial HP 30, 30, 60. |
| 250 | 16 | All triples from 1, 3, 4, 6 and 7 HP. Both request attacks, or player 0 requests attacks while player 1 requests a dodge at `w - 1` and otherwise waits. |
| 1 | 64 | All start at 255 HP. Both players repeatedly request attacks. |

In the recorded output both players hit the enemy on 10,128 ticks. On 206 ticks the enemy and at least one player died together, including 37 ticks where all three died.

The format is private to the test. Every field is one unsigned byte. Each case starts with tick count (1–64), wind-up and three positive HP values in slot order. Two requests per tick follow, with 0 for wait, 1 for attack and 2 for dodge. A zero count ends the batch.

| Zero-based output offsets | Value after one transition |
| --- | --- |
| 0–5 | HP, attack age and active dodge for each player |
| 6–9 | Enemy HP, attack age and two remembered target flags |
| 10–12 | Admitted actions by slot, including the enemy decision |
| 13–16 | Enemy to players 0 and 1, then players 0 and 1 to enemy. Zero for no hit, otherwise window index plus one. |
| 17–19 | Deaths on this tick by slot |

The Rust encoder checks strict command and event order, generations and hit start ticks as it encodes each frame. Duplicate events fail the order check. The [comparator](../tools/check/src/combat.rs) rejects length differences and reports the first unequal byte by case, tick and offset with both frames and the case input.

## Reproduce

After [Linux setup](development.md#prepare-a-fresh-environment), run from the repository root.

```bash
bash tools/check.sh quick
bash tools/check.sh combat
```

The second command checks the dependency on the proved library, compares the executable with its verdict and runs the same request bytes through both implementations. It checks malformed input and requires two source mutations to fail at the intended contracts. Allowing a repeated hit must fail `contact/unique`. Shortening immunity must fail `incoming/immune`. The printed evidence directory contains `combat.in`, `rust.out`, `rattle.out`, logs and, on success, `passed.json`.

The native test now [saves and restores](saves.md) before each step and checks the entire arena for equality. The original reference inputs and outputs remain pinned.

Run the [native tests](action.md#reproduce-the-checks) on either platform to check both profiles against the pinned input and output digests. For a direct comparison, set `TAKTVALE_COMBAT_EVIDENCE` to a different empty absolute directory for each invocation. Compare `combat.in` and `rust.out` with the Linux suite's `combat.in` and `rattle.out` respectively. The test refuses to overwrite files. Review any change in the input or projection before updating the digests.

## Recorded comparison

At [17a6424](https://github.com/crane-valley/taktvale/commit/17a6424b7ba65681b6218131789534d17ff31f11), native x64 debug and release tests on Windows and Linux under WSL used the [pinned toolchain](../toolchain.lock). All four inputs and all four outputs matched the Linux reference byte for byte. The local Linux proof build checked the upstream logic and libraries from source. The [CI trust boundary](development.md) differs for pull requests.

As a separate local control, disabling the Rust duplicate-hit guard in a disposable copy left the input unchanged and failed the native digest check. The first difference was case 0, tick 2, offset 3. Player 1 had 0 HP instead of 3.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| Input | 244,329 | `a5822ff852f3182dc8521e4644821938d9db26a7333699709808cbd5182b2805` |
| Each replay | 2,050,880 | `44fc3821cfe71247fcaee97a04fe095d7780171583e511cf1957a8f982e4444e` |
| Rattle executable and verdict | 142,152 | `b7d2c884567ee776fd9cd2e8fe755776928304f5472021d3396fcd380cca262d` |
| Rattle theorem | 2,759,619 | `827fe7e7ca956b12ef352e52fd380d581d408fb080f2bd25d2735a264ad6f6c5` |

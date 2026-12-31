# Save a placed Emberford expedition

A [world checkpoint](../action/expedition/src/frontier/world.rs) keeps the valley's
fixed origin, the world clock and the intervals spent exploring and fighting.
It embeds the entire [expedition save](emberford.md#check-a-contact-and-resume-in-another-process).
A second process can reconstruct the party from this one document.
[Regional handoffs](expedition-handoff.md) use it to prepare a crossing,
verify the destination and resume the confirmed expedition.

## Stop during combat and resume

Run these commands in PowerShell 7 with `taktvale` on the path. Use a fresh
file name. The CLI reads standard input and returns JSON. The caller owns
the file.

```powershell
taktvale --read-only frontier world schema
$start = taktvale --read-only frontier world checkpoint --sample | ConvertFrom-Json
$mid = $start.world_save | ConvertTo-Json -Depth 100 -Compress |
    taktvale --read-only frontier world resume 1801 | ConvertFrom-Json
$mid.world_save | ConvertTo-Json -Depth 100 -Compress |
    Out-File -LiteralPath emberford.world.json -Encoding utf8NoBOM -NoClobber
$end = Get-Content -Raw -LiteralPath emberford.world.json |
    taktvale --read-only frontier world resume | ConvertFrom-Json
$end | Select-Object restored, tick, stage, clocks, state, trace
$end.world_save.spans
```

Check the command status before persisting a result. Store just
`world_save`. Keep all decimal clock strings intact, including when a JSON
client only has binary64 numbers. The sample starts at `"9007199254740990"`
and ends at `"9007199254744508"` after 3,518 inputs with mission rules 2.

The optional argument to `resume` is a **local expedition boundary**.
At boundary T, inputs 0 through T − 1 have run. Request the saved
boundary to verify without advancing. A later boundary follows the mission
script and returns another checkpoint, including during combat. A request
before the save, beyond the mission budget or past an earlier terminal
state fails with exit 2 and no replacement. With no argument, play to the
end and report the ordinary expedition outcome (0 won, 3 frozen or 5
incomplete). The report includes the restored boundary, both local clocks
and four anchored `valley_positions`. During combat these are the frozen
valley positions. The fight uses its own local arena.

## Place an existing recording

Use the same explicit placement for a live party prefix or a scripted run.
The start tick belongs to expedition boundary zero, even if the recording
already contains inputs.

```powershell
$old = taktvale --read-only frontier checkpoint 901 --sample | ConvertFrom-Json
$request = @{
    anchor = @{ region = @(-2000000000, 0, 2000000000); local = @(262143, 0, 1) }
    first_tick = "9007199254740990"
    expedition = $old.save
}
$placed = $request | ConvertTo-Json -Depth 100 -Compress |
    taktvale --read-only frontier world checkpoint | ConvertFrom-Json
$placed.world_save.world_tick   # 9007199254741891
```

An existing local reader can still consume `world_save.expedition`. That
field alone loses placement and world time. A bare local save has no
implicit world origin. [MCP](mcp.md#tool-arguments) exposes the same three
operations. A Rust caller can feed live commands to `WorldJournal::step`
after `WorldSave::read(bytes)?.verify()?`.

## World checkpoint v1

* The [anchor](world-conventions.md#bounded-simulations) is XYZ in 64 m
  regions. Each signed 32-bit region index has a local remainder in
  `0..262144` at 4,096 units per metre. The entire authored XZ domain and
  terrain height range must fit, including unvisited tiles. Height is the
  terrain elevation in centimetres converted to lattice units by rounding
  to nearest, ties away from zero. Changing placement preserves local
  inputs, procedural seeds and simulation digests.
* `first_tick`, `world_tick` and `first_world` use canonical unsigned
  decimal strings through `18446744073709551615`. World time advances at
  60 Hz. When the next boundary would overflow, the journal rejects the
  step without consuming input. Each nonempty span maps local inputs
  `[first_local, end_local)` to consecutive world inputs beginning at
  `first_world`. The next state boundary is excluded.
* This ruleset allows one encounter, so there are zero to three runs.
  Entry advances wildlife. Return advances combat. The sample consumes
  the following inputs. Actual intervals are rebuilt from the verified
  recording, including manual controls and unfinished runs.

| Clock | Expedition inputs | Local inputs |
| --- | --- | --- |
| Wildlife | [0, 901) | [0, 901) |
| Encounter | [901, 3252) | [0, 2351) |
| Wildlife | [3252, 3518) | [901, 1167) |

The envelope version is independent of the mission rules. The same route
under rules 1 resumes wildlife at boundary 3,525 and ends at 3,791. The
reader always uses the rules in the embedded mission.

The [codec](../action/expedition/src/frontier/world/record.rs) caps each input at
281,216 bytes. A separate SHA-256 digest covers the domain
`taktvale-emberford-world-v1` followed by one zero byte and compact JSON
of the typed tuple `[version, anchor, first_tick, world_tick, spans, expedition]`.
The codec uses struct declaration order when re-encoding, so input key
order and whitespace can change. This detects accidental changes. Anyone
who controls the document can recompute the digest. Verification also
replays every admitted input, compares the local transcript and state,
and checks the exact ordered spans before returning a resumable journal.

This format covers one fixed placement. [Placed parties](placed-hosts.md)
use the checkpoint directly in the host log and bind their network
identity to the anchor and first tick. Plain local saves and parties
keep their previous representation.
It does not transfer ownership between regions or provide atomic file
replacement. The [round-trip tests](../action/expedition/tests/world_checkpoint.rs)
exercise replay, manual controls, limits and rejection cases. Formal
verification of the combined world and expedition rules remains open.

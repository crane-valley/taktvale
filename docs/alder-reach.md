# Alder Reach

Use the [3D player](alder-player.md) to gather, build and record new
orders. The [harvest fair](../viewer/alder-reach/scenes/alder-fair.json) uses the
same contract as the crossing example. Pass either plan to the action
CLI or MCP to inspect the ledger without a window.

Use the [settlement brief](settlement-authoring.md) to give the four builders
goals. The composer turns gathering, crafting and deliveries into a checked
plan using the existing operation IDs and receipt protocol.

## Replay the example

Build the [Rust action CLI](development.md) in `action`. The following
commands assume `taktvale` is on your path. Use the [editable plan](../action/settlement/content/alder-reach.json)
or the embedded sample. The commands in this section run in memory.
Use the separate [settlement host](settlement-storage.md) to publish,
recover or transfer a settlement.

```sh
taktvale camp sample
taktvale camp schema
taktvale camp run --sample
taktvale camp inspect 5 --sample
taktvale camp inspect 8 --sample
taktvale camp run < settlement/content/alder-reach.json
```

The sample response wraps the editable object in `plan`. Pass that object
directly on stdin or as `plan` to the equivalent MCP tool. The input limit
is 131,072 bytes and 2,048 commands. `inspect` takes a zero-based **input
index**. A single input may advance many ticks or unlock multiple receipts.
Check `reply.status`, each receipt's `effect` and the final `waiting` lists.
A successful replay can include intentional conflicts and refusals.

At index 5 player 1 requests the move from [254,254] to [258,254].
Chunk 1 is unloaded. Inspect the player's pack, location and pending
request [1,1,3]. The next harvest is held behind it. Input 8 loads the
destination at tick 125 and commits both operations in sequence. Try
changing the load to a second unload. The first player stays in chunk 0
and later requests cannot overtake the crossing. Restore the original
and inspect input 13 to see player 2 take the stone from storehouse 10000.

## Rules and compatibility

This first settlement uses a new version 1 map, command and rules contract.
It leaves Room, the action checkpoint, the session protocol, Lantern Tor,
Bellback, the party recording and all existing proof assumptions unchanged.
Proof of transactional storage and full-rate equivalence of sleeping worlds
are outside its scope.

Use four 64 m chunks in a two by two square. Global positions are pairs
of nonnegative quarter-metre grid coordinates in X and Z, below 512.
Each grid unit is 1,024 simulation units. Chunk ID is X divided by 256
plus twice Z divided by 256, using integer division. Derive ownership from
a single authoritative position. Moving across a seam changes that position
once. No other chunk owns a writable copy.

Four stable player IDs (1 through 4) share a map with up to 96 renewable
nodes. Node IDs start at 100, building IDs at 10,000. A pack holds 32 units.
A storehouse holds 96. The five stock counts in order are timber, stone,
fruit, boards and axes. The host checks every ingredient and the resulting
capacity before spending. Gathering yields one unit, or two units of timber
or stone with an axe if the node has enough and the player has energy. Recipes turn stock into a
board or axe, or a fixed hearth, storehouse or cabin. Transfers can reach
another pack or a storehouse. Each receipt records the persistent target.
Harvesting costs one energy down to zero. Eating one fruit restores up
to 25 energy. Every 600th tick costs one energy unless a loaded hearth or
cabin is in range. At zero energy an axe loses its bonus. Nodes and
buildings occupy distinct cells. In this grid experiment structures
are interaction sites and do not block walking.

One move travels a nonzero offset up to eight cells per axis. Both side
chunks of a diagonal seam crossing must be loaded. Interactions require at most eight grid units of Euclidean range.
Moving outside the world, unreachable targets, invalid actions or amounts and
unaffordable changes produce a committed refusal with no economic effect.
Keep independent source and sink totals for every material. All available
stock plus all material spent must equal starting stock, growth and crafting
output after every step. A full pack cannot partly harvest a two-unit yield.

### Ordering

A submission contains the player's persistent ID, generation and positive
sequence number. Each issuer starts at generation 1 and sequence 1. Commit
only the next number. Hold at most 32 successors beyond it. Retry an identical
pending command without inserting a second copy. Reject a conflicting body
for any remembered ID. Retain the most recent 1,024 committed results per
issuer, including refusals. An older retry, an expired generation or a gap
outside the window requires a fresh read. No retries run the operation again.

When a needed chunk is unloaded, retain the whole request, with no partial
transfer. On load, retry blocked heads in issuer order and release successors
in sequence. Record the actual execution tick. Keep an ordered notification
queue. Acknowledge the next ID only, and ignore duplicate acknowledgements.
Apply backpressure before evicting any unacknowledged outcome. Renew an
issuer generation only when no work or notifications remain and only from
the expected active generation. Session changes do not rotate player IDs.

### Time

The authority advances a logical 60 Hz clock. In stable chunk order,
catch up before contact. Active runs each tick. Low runs six successive
steps every sixth local tick. Sleep uses elapsed-time regrowth without
combat. Unloaded freezes production until explicit load. Mode transitions
settle outstanding growth first. Occupied chunks stay active, as do loaded
neighbors whose bounds lie within 16 cells along both axes. The only
autonomous Low work is regrowth. The implementation combines complete
six-step groups with a closed-form counter, capped at the node capacity.
Partial credit is lost when the node is full. Sleep settles only on a
transition, using the same growth rule. An unloaded node retains its credit. There is
no unprocessed velocity, autonomous travel or combat in this sample.
Promote any loaded destination before interaction. Log transitions and
actual resume ticks so a replay can explain deferred work.

### Durability boundary

The deterministic state includes every pending command, outcome, unseen
notification and generation. The storage layer must publish the full
effect of one input, including released successors, before emitting a
notification. Replaying committed records from a valid checkpoint must
regenerate the same results. A consumer persists its own deduplication key
with its effect before acknowledging delivery. In-memory replay alone
cannot demonstrate crash safety.

## Reproduction evidence

Windows x64 and Linux x86-64 debug and release tests produced the
same result. The release CLI responses to the full replay and input 8
matched across both hosts after newline normalization. The sample commits
29 operations from two issuers, visiting chunks
0, 1, 3, 2 and 0. One retry returns a cached receipt and one conflicting
body is rejected. No work or notifications remain after 64 inputs at
tick 1,325. The settlement contains one storehouse, one hearth and one
cabin. Material accounting includes renewable nodes, packs and buildings.

| Units | Timber | Stone | Fruit | Boards | Axes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Initial supply plus creation | 147 | 133 | 46 | 4 | 1 |
| Spent | 9 | 6 | 1 | 4 | 0 |
| Remaining | 138 | 127 | 45 | 0 | 1 |

The input and reply trace is
`05e39570540e8723d5b4a9c141c276e3753689cc242cc901e2ecb06f12355ffd`.
The complete state digest, including the retained history, is
`08f60fe3e2f124824b28ae567f34e7a4861a8e9c70c2b9cd76dd5dedb678154a`.
Both are SHA-256 over version-specific compact JSON. The trace starts
with the bytes of `TV-camp-1` and the lowercase map digest, followed by
each input and its reply serialized as a pair. The state digest covers
private counters and queues omitted from the compact inspection view.

[Tests](../action/settlement/tests/camp.rs) cover both ends of the retention window,
generation rollover, interrupted delivery, resource accounting under
12,000 repeat submissions, loading the two side chunks of a diagonal
crossing, deferred regrowth and wake-up. These are executable checks.
The [storage checks](settlement-storage.md#recovery-checks) interrupt a
separate writer process at publication and notification boundaries.

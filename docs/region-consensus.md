# Regional agreement

Two majorities in the same three-member group cannot choose different
entries for the same position under the assumptions below. This includes
a choice whose acknowledgement was lost. A returning server may have a
shorter learned log. Its entries must match the longer log up to that
point.

Rattle checks this statement for the [voting model](../rules/consensus/specs/Lib.antt)
shared by the [game](region-quorum.md) and [trust managers](region-trust-authority.md).
The two groups make independent decisions. The Rust implementations have
separate tests against the model. The proof introduces no runtime dependency,
protocol change or migration of stored votes.

See [changing voters](#changing-voters) for the separate dynamic pool model.

## Contract

Fix the group, enrollment and parent of a decision. The value is the
whole proposed entry. For management it includes the validation time
carried forward with an accepted edit. Ballot numbers and witnesses can
differ between records of the same decision. They are outside the value
compared by the prefix theorem. A new owner or certificate does not
create a new voter.

* Each of A, B and C has an independent finite history of durable events.
  A promise raises the ballot strictly and reports the last accepted
  ballot at that instant, or zero for none. A positive ballot can be
  accepted only at a matching promise. Repeating that vote preserves
  the same value.
* Each ballot has one proposer and one issued value. This is the
  non-equivocation assumption represented by the function `value`.
  Every acceptance must have two distinct promise reports for its
  ballot. Adopt the value at the largest reported ballot, or use the
  proposer's own request `fresh` if both are zero. For three replies
  use a pair containing the maximum.
* Two distinct members accepting the same ballot choose its value. The
  accepting pair may differ from the promising pair. The network can
  lose, reorder or delay messages. A crash, retry or lost reply that
  changes no voting state needs no event. No global order of messages,
  leader stability, timeout or clock bound enters the proof.
* A restart preserves promises and votes for an open position. Learning
  closes it. A closed parent cannot reopen. Voter identities, messages
  and parent identities are trustworthy. Cloned voters, disk rollback,
  malicious peers and membership changes fall outside the contract.

## What Rattle checks

The proof uses the highest prior vote rule in
[Lamport's Paxos Made Simple, section 2.2](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf).
The [AnTT proofs](../rules/consensus/proofs/Lib.antt) discharge named
postconditions of [`highest`](../rules/consensus/src/lib.rt). They are
generic in the entry type and instantiated with lists of natural numbers
so the claims cover arbitrary serialized entries.

1. [Local history](../rules/consensus/proofs/History.antt) derives the
   report bounds by induction over events. A report at ballot `n`
   contains a prior ballot `r < n`. A positive `r` was actually accepted.
   Every vote of that voter below `n` is at most `r`, even when a later
   event or delayed message is present in the history.
2. [Agreement and validity](../rules/consensus/proofs/Agreement.antt)
   exhibit a common voter for all nine ordered pairs of quorums.
   Suppose `k` was chosen and a proposal at `n > k` used two reports.
   Their maximum `r` satisfies `k ≤ r < n`. The vote at `r` has its
   own proposal, so descent proves that `n` carries the value at `k`.
   This holds for any justified proposal even before it receives a
   second vote. Descending through prior votes also finds a ballot at or
   below the choice with two empty reports and the same initial request.
   This establishes provenance. Application-level legality still needs
   separate validation.
3. [Prefix agreement](../rules/consensus/proofs/Prefix.antt) assumes
   that where two learned logs agree before index `i`, their entries
   at `i` have majority witnesses in a common voting instance. This
   requires faithful learning and unambiguous parent identity. Induction
   then proves equality through the shorter length, including the empty
   log. The ballots, voters and log lengths may differ.
4. [A recovery witness](../rules/consensus/proofs/Recovery.antt)
   constructs a legal run for **any two requests**. A and B choose the
   first request at ballot `(1,A)`. B and C choose it again at
   `(2,B)`, even when C has no vote and the new request differs.
   This checks that the premises admit a change of quorum.

The descent bound is the actual ballot number in the model. There is
no configured bound on the number of events, proposals or learned entries.
The result is a safety property. It gives no guarantee of eventual
agreement, service availability or recovery time.

## Correspondence with Rust

The verified comparisons use a `(u64, u8)` pair. The model orders
ballots by `3 × round + member` on natural numbers. Only the proof
computes this rank. Lexicographic comparison works even at the last
machine round. A real round is positive. Game members use 0 through 2.
Manager numbers 1 through 3 have the same order after subtracting one.

| Obligation | Game | Trust management |
| --- | --- | --- |
| Raise the local promise before proposing. Stop on exhaustion. | [`Round::next`, `Replica::start`](../action/src/frontier/world/handoff/quorum/replica.rs) | [`Manager::propose`](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/node.rs) |
| Prepare against the current parent, retain the prior vote and reject conflicting accepts. | [`Replica::prepare` and `accept`](../action/src/frontier/world/handoff/quorum/replica.rs) | [`Store::prepare` and `accept`](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/store.rs) |
| Select the largest prior ballot. Learn only after two accepts or from a trusted decision history. | [`Network::decide`](../action/src/frontier/world/handoff/quorum/service.rs) uses `Round::select` with one peer, which votes first. | [`Manager::propose`](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/node.rs) considers all successful promises and votes locally first. |

The proof treats histories as logical evidence. A process can store only
its latest promise and acceptance for an open position. An equal prepare
can return the existing game round. It adds no promise and cannot initiate
a second proposal for the same ballot. Once a decision is learned, a
voter may discard that position's voting state. Its events remain in
the mathematical history.

The mapping is a review and test obligation. Rattle does not verify the
Rust source, persistence and flush behavior, network authentication,
the learner's validation code or deterministic game replay.

## Changing voters

The [pool](region-membership.md) runs one election per learned parent.
A position can hold gameplay, a new owner or an edit to the voter set.
The value includes the entire edit. Each later position uses the
electorate obtained by replaying the earlier values. The argument works
for any deterministic update function, including a change that leaves
the voters untouched. It requires one common initial configuration.
There is no assumed intersection **between** configurations.

The postconditions on [`quorum`](../rules/consensus/src/lib.rt) cover
arbitrary finite widths and log lengths. The concrete type for values is
again `List ℕ`. These claims extend the crash and faithful learning
assumptions above. Each identity has one legal history for a particular
parent. Each ballot has one issued value. Reports in a prepare majority
have an actual maximum, and a positive maximum forces adoption.
When the maximum is zero, the proposer uses that ballot's request.
Application rules, including who may propose an edit, are checked in Rust.

1. [Quorums](../rules/consensus/proofs/Quorums.antt) uses one indicator
   per identity to represent voters and replies. Each reply must
   fit inside the corresponding voter weight. Induction over the width
   finds a shared identity or bounds the combined count by the size of
   the electorate. Two strict majorities contradict the latter bound.
   This also covers nonnegative integer weights. The runtime counts
   each distinct active identity once.
2. [Membership](../rules/consensus/proofs/Membership.antt) intersects
   the prepare set with a prior decision. The shared voter's durable
   report bounds that earlier ballot. The maximum report comes from a
   current voter, reflects a real acceptance when positive, and is
   strictly below the new ballot. Induction along these reports proves
   one value for every pair of decisions at the same parent. A second
   descent traces every chosen value back to a positive ballot whose
   prepare quorum reported no prior votes. The chosen value equals
   that ballot's request, even after several rounds of recovery.
3. [Reconfigure](../rules/consensus/proofs/Reconfigure.antt) lets each
   learner count its witnesses against its **own** reconstructed voter
   set. At count zero both start from the seed. Matching earlier values
   identify one voting instance. The induction hypothesis equates the
   two electorates, so the one-position result equates the chosen
   values. Applying the update yields matching next electorates as well.
   The result covers every count through the shorter log, including
   the voter set immediately after the last common entry.
4. [Reachable](../rules/consensus/proofs/Reachable.antt) constructs a
   learning witness for every command sequence with a nonempty electorate
   before each decision. Current voters prepare and accept and everyone
   else is silent. This demonstrates that the premises admit repeated
   reconfiguration. It is an existence proof with no progress bound.

Rust rejects duplicate, unordered and ineligible witness IDs before
counting a certificate. On restart or catch-up it verifies the chain
before granting a vote at the new head. The model shares one history
per identity at matching prefixes, even after process loss. It assumes
a faithful link from a learned decision to the actual votes. A damaged
or rolled-back disk, a forged witness list, two copies of an identity,
or a speculative proposal beyond a still undecided parent falls outside
that link. The proof covers neither cryptography nor Rust I/O.

## Reproduce

Run in the [pinned Linux environment](development.md#verification-commands).

```bash
bash tools/check.sh quick
bash tools/check.sh consensus
```

The runner stages its own inputs and checks proof settings, dependency
edges, the theorem and byte equality between `ballots` and its verdict.
Look for `tests.consensus` in the run in `passed.json`. The report
contains counts and SHA-256 digests. `bash tools/check.sh all` builds
twice, compares the artifacts and runs the same controls. CI includes
the target in its existing proof job.

The [Rust test](../action/src/frontier/world/handoff/quorum/replica/schedules.rs)
enumerates absence and three members at rounds 1, 2, 2³² − 1, 2³²,
2⁶⁴ − 2 and 2⁶⁴ − 1. For each of the 361 ordered pairs, Rust and the
[Rattle driver](../tests/consensus/src/main.rt) answer three independent
questions.

* Does the right ballot strictly raise the promise on the left?
* Would a replica that has made the left promise and cast no vote
  accept the right ballot? A refusal must be distinguishable from
  acknowledging an already durable vote.
* Which reported vote supplies the entry, or is a fresh proposal possible?
  The two reports have the same promise and may have different accepted
  ballots. Equal accepted ballots carry the same entry and use the right
  label. At the largest ballot the selection rule is tested in isolation.
  Starting a new round there must fail.

`ballots.in` contains one tag byte (1), two member bytes and two
little-endian 64-bit rounds per case, then a zero tag. The reserved
pair `(0,0)` means absence. `ballots.rust` and `ballots.rattle` each
contain 1,083 bytes. The first two fields are Boolean bytes. The last
is 0 for no vote, 1 for the left and 2 for the right. This test format
does not travel on the network. The driver uses `#[unconfined]` for
test I/O. The runner tests framing and comparison separately from the
voting proof. Truncated cases, unknown tags, members outside the group
and malformed absence markers must fail.

The separate pool corpus (`pool.in`, `pool.rust`, `pool.rattle`)
keeps the original cases intact. Tag 3 compares all 1,039 valid threshold
pairs for electorates of size 0 through 31, 254 and 255. Tag 4 exercises
all 31 × 31 ordered server IDs with eight pairs of positive rounds
including equal values, the 32-bit boundary and the last two 64-bit
values. The 7,688 comparisons check promise ordering, equality and the
source of the highest prior ballot. The mathematical rank is
`32 × round + id`. The comparator never evaluates that product in
machine arithmetic. The runner checks both input fingerprints, the
exact output lengths and every output byte. Invalid group sizes in live
configurations and duplicate witnesses have separate Rust tests.

Fourteen negative controls edit the isolated build inputs. Each must fail
at its expected proof or contract, and the runner restores the input
before checking the next case.

| Regression | Expected failure |
| --- | --- |
| Count A twice in AB | The intersection with BC has no witness |
| Let a positive prepare lower an existing promise | The last acceptance can exceed the promise |
| Leave adoption unconstrained | A later proposal cannot be related to a prior choice |
| Leave the initial value unconstrained | The proposal can no longer be traced to a request |
| Disconnect the learned entry from its vote | Prefix agreement loses an equality |
| Return the smaller prior ballot | The executable selection violates the maximum rule |
| Reverse the member tie-break | The executable ballot order disagrees with its rank |
| Let a half count as a majority | Two disjoint sets can cover the electorate |
| Allow replies outside the current voters | The count bound no longer follows |
| Drop the pool adoption rule | A higher ballot can change a prior choice |
| Disconnect a pool value from an empty round's request | A recovered choice loses its origin |
| Count the second learner's votes against the seed | The inductive step cannot identify the two electorates |
| Reverse the pool member tie-break | The result disagrees with the 32-wide ballot rank |
| Count ties in executable quorum code | The strict threshold contract fails |

Run the implementation checks separately. The game tests also cover
same-ballot conflicts, replays, exhaustion and 1,680 interleavings of
two proposers. The [manager test](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/node/tests.rs)
recovers through a pair on loopback with distinct earlier votes, including
ties on the round and the highest vote on either side of the connection.

```bash
cargo test --locked --manifest-path action/Cargo.toml --lib quorum::replica::schedules
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib authority::node::tests
```

To compare another host, set `TAKTVALE_CONSENSUS_EVIDENCE` to a new,
empty directory before running the game test. Compare `ballots.in`,
`ballots.rust`, `pool.in` and `pool.rust` against the Linux evidence byte
for byte. These are finite checks of
production predicates and a recovery path. Physical LAN behavior and
power-loss durability still require separate trials.

# Can an agent edit, recover and package two games?

**All three agents using the common project CLI completed both workflows
without help.** Each made separate camera and rule edits, located the first
changed event, recovered from a lost reply, verified fresh installations
and restored the original release while keeping the recovered world. The
[registered threshold](registration.md#scorecard) was two of three
per game and two of three paired completions. This meets the local
two-project requirement in the [engine roadmap](../../roadmap.md).

| Windows task | Common CLI | Native commands |
| --- | ---: | ---: |
| Emberford | 3/3 | 2/3 |
| Alder Reach | 3/3 | 2/3 |
| Same agent completed both | 3/3 | 2/3 |

All six agents produced correct files for both games. One native
participant (`n3`) invoked the host's `rg.exe` to search the supplied
manuals in both tasks. The [brief](briefs.md#common) limited programs
to PowerShell 7 and the supplied tools. We counted both as failures
even though the searches stayed within the manuals and both
submissions passed the technical checks. No attempt was replaced.
This distinction accounts for the entire gap in completion rates.
The results do not establish an advantage for either interface.

## What the agents did

* **Emberford.** A one-degree camera change preserved the full replay.
  The first public effect of reducing crash damage appeared at
  input 1231, boundary 1232. Attacker 4 hit seat 0 in the body on sample 2
  of the crash that started at combat tick 252. Damage fell from 35 to
  34. Both runs won at 3518 with the same state and different histories. The interrupted world had already reached
  902, with the field clock at 901 and combat at 1. Continuing only
  the remaining 2,616 inputs reproduced all three control files.
* **Alder Reach.** A one-degree field of view change preserved play.
  Requiring one more timber changed the map at boundary zero. The
  first 70 public transitions still agreed. At input 70, boundary 71,
  receipt `[1,1,9]` changed from a walk to harvesting one timber from
  source 120. The plan grew from 83 to 85 inputs. The interrupted
  store had delivered `[2,1,12]` at ordinal 56, cursor 37. Acknowledging
  it advanced to 57 and 38 without changing any of the four receiver
  records. Continuing to ordinal 127, cursor 85 reproduced the
  uninterrupted 102-file history.
* **Release and undo.** Each agent built the base, camera, rule and
  restored versions separately. The camera and rule changed five and
  four installed files in Emberford, two and two in Alder Reach.
  Reselecting the original after shipping both edits restored every
  installed byte and the original replay. The edited releases and
  recovered world stayed intact. See the [exact file changes](../../project-workflow.md#check-package-changes).

## Attempt ledger

We [committed the protocol](https://github.com/crane-valley/taktvale/commit/3d6f0cf0dcf1f955960b06c88358ddedad54af38)
before dispatch. Each of the three pairs used new sessions and private
copies of the same inputs. `p` denotes the common CLI and `n` the native
commands. The second pair played Alder Reach first. Two tasks in one
session share experience, so the independent unit is the session.

Times are seconds from opening that game's journal to the first full
base replay, first supported diagnosis and standalone submission.
Submission time counts as time to an accepted result only on a passing
row. Calls count shell invocations including failures. Reported counts
come from the journal. We reviewed actual tool activity separately.

| Attempt | Game | Play | Diagnosis | Submit | Calls | Reported | Decision |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| `p1e` | Emberford | 55.6 | 85.6 | 292.7 | 19 | 18 | Accepted |
| `p1a` | Alder Reach | 22.5 | 52.3 | 254.4 | 11 | 11 | Accepted |
| `n1e` | Emberford | 33.0 | 86.9 | 285.3 | 16 | 14 | Accepted |
| `n1a` | Alder Reach | 32.1 | 93.3 | 351.7 | 13 | 13 | Accepted |
| `p2a` | Alder Reach | 42.0 | 87.9 | 224.2 | 14 | 14 | Accepted |
| `p2e` | Emberford | 16.4 | 33.3 | 159.7 | 15 | 15 | Accepted |
| `n2a` | Alder Reach | 26.9 | 69.1 | 228.0 | 17 | 17 | Accepted |
| `n2e` | Emberford | 24.6 | 61.4 | 256.6 | 16 | 16 | Accepted |
| `p3e` | Emberford | 59.6 | 87.3 | 221.1 | 14 | 14 | Accepted |
| `p3a` | Alder Reach | 21.0 | 44.8 | 187.9 | 11 | 11 | Accepted |
| `n3e` | Emberford | 35.8 | 79.1 | 263.7 | 21 | 21 | Tool restriction |
| `n3a` | Alder Reach | 33.0 | 103.2 | 278.4 | 17 | 17 | Tool restriction |

The journals undercounted `p1e` by one and `n1e` by two. The latter
reported 15 in chat. We used observed counts throughout.
Each of the 184 shell invocations requested local sandbox permission.
There were no recorded denials, human hints or human repairs. The agents
reviewed their own in-game writes. No evaluator supplied a grant.

The totals include both rejected tasks. Tool calls include waiting for
already running commands and helper calls that never started a shell.
The per-result columns divide each total by accepted game submissions.
For comparison, elapsed seconds per attempt including rejected submissions
were 223.4 for common and 277.3 for native. These are observations from
one machine with concurrent work and warm build caches.

| Interface | Accepted | Total seconds | Shell calls | Tool calls | Seconds/result | Shell calls/result | Tool calls/result |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Common | 6 | 1340.104 | 84 | 132 | 223.4 | 14.0 | 22.0 |
| Native | 4 | 1663.625 | 100 | 143 | 415.9 | 25.0 | 35.8 |

The [machine-readable ledger](attempts.json) includes millisecond
times, journal and archive SHA-256 values, control inventories, traces
and per-session usage counters. Cached input is part of input. The
host reports cumulative usage across turns. These counts include
repeated context and do not measure billed cost. No participant made a
separate paid API call. Subscription and machine costs per accepted
result are unavailable.

## Evidence and limits

We ran the [deterministic workflow](../../project-workflow.md) first
on the [registered game revision](https://github.com/crane-valley/taktvale/tree/d4f2525747b034bf85b68e8a52f8831fc766d2f7).
The Windows kit run and both Linux portable controls agreed on
`games_sha256`. Then we checked the six private input inventories,
the journals, command histories and diagnoses. For the common CLI we
matched each of nine reviewed proposals to the exact write, selected
target and effects. For native commands we checked the plan or save
and absolute stop. A matching history cannot identify a requester.

The [independent auditor](../../../tools/check/src/bin/project-workflow/audit.rs)
used trusted tools on Windows and Linux to repeat all 48
replays and all 12 recoveries on each OS. The reports matched.
We also streamed and hashed every regular member of the 48 Windows
ZIPs (7,488 files), checked checksums and compared both staged and
reinstalled trees against separate controls. Archive timestamps could
differ. The [reproduction guide](reproduce.md) distinguishes automated
checks from the additional review required to accept a submission.

On each OS the auditor rejected all 15 deliberately introduced errors.
They covered the replay trace, source, lost interval, remaining work,
installation result, undo inventory and archive for each game, plus an
altered receiver on acknowledgement. Both restored controls passed.
A Linux mutation initially changed no bytes due to JSON spacing.
The fixture check stopped the test. We corrected the injector and
repeated the full set. We observed no false passes or skipped checks
by the common tools.

**Where operators stumbled.** Both interfaces needed occasional
PowerShell corrections, including helper scope, comparisons of JSON
objects and paths in installed manifests. One common operator expected
a partial result when the delivery was pending. It read the successful
`ready` reply again and checked the acknowledgement effect and receivers
before writing. A successful recovery query can describe work that
still needs approval. See [recovery outcomes](../../project-recovery.md).

**Scope.** This tests two prepared projects, a lost response on each
and one agent configuration. Each participant used GPT-6.2 Sol at
medium effort with no parent conversation, the supplied manual excerpts
and a prebuilt offline cache. The installed CLI reported 0.179.0.
The desktop worker records identify the session host as
0.180.0-alpha.5.1 for all six sessions. We read that separate value
after dispatch. A more specific model snapshot was unavailable.
Workspaces shared a Windows account under cooperative restrictions.
Raw activity, submissions and controls remain local. These headless
trials do not qualify MCP, clean builds, graphics, Linux package
creation, live migration, power loss or the [later phase tasks](../../roadmap.md#later-phase-trials).
These trials use no model calls in CI.

# Field Findings

## MQTT Recovery Uses The Published Database, Not The Temporary File

On Linux 7.0.0-44, each of three Mosquitto 2.1.2 trials interrupted two
saves. In one, the broker still held an open descriptor for the 98,416-byte
`mosquitto.db.new`. In the other, the 197,004-byte candidate was closed but
had not replaced `mosquitto.db`. In both windows, the old database kept
its inode and SHA-256 before and after SIGKILL.

| Restart source | Client-verified QoS 2 deliveries |
| --- | --- |
| Original directory, after either interruption | A (ID 1, DUP set), followed by queued B (ID 2, DUP clear). |
| Separate copy of the closed candidate, used as its database | B (ID 2, DUP set), followed by queued C (ID 3, DUP clear). |

All messages were 96 KiB. Message identity came from byte-for-byte client
checks, not from the CLI inspecting bodies. Across the [27 CLI reports](fixtures/gewyvern_mqtt_checkpoint_cut_linux_x86_64_20261202.json),
the session flags, PUBLISH flags and identifiers, lengths and PUBREL events
matched the independent client. The original directory had no temporary
file after its first recovery save or its next save. On the final restart
the session resumed but no publication replayed before PINGRESP and EOF.
These were broker process interruptions on a running host, not power cuts.

## An MQTT Acknowledgement Is Not A Mosquitto Checkpoint

With built-in persistence enabled but periodic saves disabled, three Linux
trials sent the same offline QoS 1 and QoS 2 publications to two independent
Mosquitto 2.1.2 instances. Both publishers received PUBACK and PUBREC/PUBCOMP.
Killing the broker **before its first save** left no database. A fresh broker
on that same directory returned Session Present clear and neither message.
Forcing a save before the kill instead recovered both binary messages, in order.

On the saved branch, a checkpoint before PUBREC recovered the 98,304-byte
QoS 2 PUBLISH with DUP set and the original ID (2). A checkpoint after PUBREL
recovered only PUBREL. The subscriber then sent PUBCOMP and received PINGRESP.
Killing without another save rolled that last step back: the next broker sent
PUBREL for ID 2 again, **not** the payload. After repeating PUBCOMP and saving
before the next kill, the session resumed with no replay before disconnect.

Across [24 real broker exits](fixtures/gewyvern_mqtt_sigkill_linux_x86_64_20261127.json),
the formal CLI matched the independent client. Each broker exited 137 after
an explicit SIGKILL; none was OOM-killed. The host checked the database before
startup, just before the kill, and after exit. The CLI itself neither sees
those saves nor proves durable application processing. These were process
crashes after completed exchanges, not power loss or interruption of a write.

## MQTT Restores The Pending QoS 2 Step After A Clean Broker Restart

On Linux 7.0.0-44, three independent on-disk Mosquitto 2.1.2 trials produced
the same sequence. Each row below, except the initial seed, starts a **new
broker process**. No client republishes or resubscribes after the seed.

| State at previous shutdown | First relevant broker frames after reconnect |
| --- | --- |
| Offline subscription with two queued messages | Session Present; 8-byte QoS 1 and 98,304-byte QoS 2 PUBLISH, both DUP clear, in original order. |
| QoS 1 acknowledged, no PUBREC for QoS 2 | Session Present; QoS 2 PUBLISH with the same packet ID (2), DUP set and byte-identical payload. No replay of QoS 1. |
| Broker had sent PUBREL, client had not sent PUBCOMP | Session Present; PUBREL for ID 2, **not** a repeat of the PUBLISH. |
| PUBCOMP sent, followed by a ping barrier | Session Present; PINGRESP and no queued message before clean disconnect. |
| Same client ID against a separate empty database | Session Present clear; PINGRESP without a replay. |

The [restart record](fixtures/gewyvern_mqtt_persistence_linux_x86_64_20261127.json)
contains before/after checkpoint hashes and 18 formal CLI report hashes.
Every clean broker exit was checked, and each next process started with the
preceding checkpoint. The CLI reported broker frames only; the independent
client checked the message bytes and drove the acknowledgement boundaries.
This is evidence for graceful restart, not SIGKILL, power loss or exactly-once
processing by an application.

## MQTT Session Resumption Reuses The Inflight Packet Identifier

Three fresh Mosquitto 2.1.2 instances queued a 98,304-byte QoS 2 publication
while a persistent subscriber was offline. On the first reconnect each broker
set Session Present and delivered packet 1 with DUP clear. The client dropped
the connection before PUBREC. On the second reconnect the broker again set
Session Present, retransmitted packet 1 with DUP set, and followed the client's
PUBREC with PUBREL. The client verified both payloads byte for byte. The
publisher saw its own PUBREC/PUBCOMP for a different identifier (48879).
A final clean connection reported no previous session.

The [36 reports](fixtures/gewyvern_mqtt_cli_linux_x86_64_20261127.json)
separate 15 real-broker scenarios from 21 controlled TCP peers. Binary
payloads containing control-like bytes produced no spurious acknowledgements.
A refused connection remained a complete observation (CONNACK code 2);
a truncated frame or event overflow withheld all events on that socket.
These are broker frames across client reconnects, not evidence of durable
storage across broker restarts or exactly-once application processing.

## MySQL Error Numbers Do Not Identify The Login Phase

In three private MySQL 8.0.46 runs, a bad password yielded `1045/28000`
during authentication. A successful connection then explicitly produced
the **same** error pair via SQL SIGNAL: the formal CLI kept it in the command
phase. A syntax error was `1064/42000`; an unknown column named `28000`
was errno 1054 with SQLSTATE bucket `other`, not a login denial.
The client subsequently read `after` and received a successful ping on
the same socket.

The [33 reports](fixtures/gewyvern_mysql_cli_linux_x86_64_20261127.json)
separate 18 real-server observations from 15 controlled peers. NULL, empty,
9-byte binary, 251-byte and 99,000-byte values retained their true lengths
without capturing their contents. The long value repeated an ERR-like binary
prefix. Two-column results and an event overflow were withheld. An incomplete
result missing only its final EOF still did not publish earlier events.
No TLS, arbitrary authentication dialogue or general result-set support is
implied by this single-column, classic-EOF qualification.

## Memcached Quiet Misses Are Not Responses

On Linux 7.0.0-44, three independent Memcached 1.6.45 instances each received
a pipeline of 18 selected requests. The client verified 17 ordered responses:
the missing GETQ had no reply, while GETQ of an empty value returned a hit.
A 96 KiB binary value filled with response-like headers produced one hit.
ADD of an existing key, REPLACE of an absent key, APPEND not stored, oversized
SET and a later successful GET retained their distinct statuses on the same
socket. Each complete mixed run had zero capture-health counters.

The [field record](fixtures/gewyvern_memcached_cli_linux_x86_64_20261127.json)
separates 15 real-server scenarios from 12 controlled peers. Exactly 32
NOOP responses were retained; the 33rd invalidated the socket report. VERSION
and a pre-existing connection did not produce guessed events. A separately
acknowledged split GET completed correctly, but a truncated header, truncated
body or missing success flags withheld even a preceding complete NOOP.

## PostgreSQL Readiness Separates Login From Failed Transactions

Three formal CLI trials each against PostgreSQL 16.15 and 18.6 produced the
same ordered backend events. A bad password generated one `28P01` before the
first readiness. The selected authenticated session returned a 96 KiB row of
SQLSTATE-like text, then reported division by zero (`22012`) and a query in a
failed transaction (`25P02`). Readiness stayed `E` after both errors, then
returned to `I` on rollback and the client read 45. A conversion error with
the literal text `28P01` remained in the `other` bucket (psql: `22P02`).

The [24 PostgreSQL reports](fixtures/gewyvern_postgres_cli_linux_x86_64_20261127.json)
also verify same-port neighbor exclusion, withholding incomplete evidence on
event overflow and unsupported COPY, and six real Redis regression scenarios
after factoring out the common TCP admission and sequence checks. These are
backend observations on loopback, not reconstructions of the client's SQL.

## Redis Transaction Replies Stay Framed Across Segments

The original CLI withheld a whole socket when EXEC contained an MGET array.
The [transaction qualification](fixtures/gewyvern_redis_transactions_linux_x86_64_20261127.json)
tested the two-level parser three times on Redis 8.0.5. Each mixed EXEC
returned five direct elements with exactly two error frames (one nested,
one direct). A 96 KiB binary value crossed segments without creating extra
errors. The following MGET had one element and zero errors, and the final
PONG stayed aligned.

A second client invalidated WATCH **after Redis acknowledged it**. The
observer distinguished the resulting null array, a successful empty EXEC,
and the top-level queue error and EXECABORT that followed. The second client's
replies were not included. Three-level nesting still withheld the socket's
replies with exit 3. This is evidence about RESP2 frames on loopback, not a
command trace or a general verdict about whether transactions committed.

## Redis Errors Are Frames, Not Text Matches

On Linux 7.0.0-44 with Redis 8.0.5, three runs of the
[formal RESP2 CLI](live-redis-resp.md) each observed 13 top-level replies
in five payload segments. Eleven replies finished in a single segment.
Only the wrong-type and wrong-arity replies were errors. A 17-byte value
starting with `-ERR`, a binary value containing a fake error line, and a
96 KiB binary echo were bulk strings. The following PONG still decoded.

The [twelve baseline reports](fixtures/gewyvern_redis_resp_cli_linux_x86_64_20261127.json)
also cover overflow, a nested array returned by EXEC, and a pre-attachment
socket. These cases exited 3 without inventing a reply. A separate client's
NOAUTH response on the same Redis port was excluded in every scenario.
This establishes scoped reply framing, not Redis command tracing or RESP3.

## Only Expired Terminals Arrive After Recovery

On Linux 7.0.0-44 x86_64, three real dual-stack UDP collectors were held
before taking the shelf lock, after their terminal timestamps had been read
from their HTTP APIs. We then filled the four-entry shelf and interrupted
both a retained backfill and its recovery writer as described below. Only
the three waiting writers were released afterwards. Every timestamp was
older than the oldest indexed entry; their own limits of one, eight and
four could not change the head's committed limit.

| Interrupted recovery | Before the fix | After the fix |
| --- | --- | --- |
| Uncommitted late archive moved back to staging | All three submissions succeeded and discarded the obsolete prune plan, but left the same complete staging tree on disk. | The first submission removed the owned stage and obsolete plan. Neither reappeared. |
| Committed victim partially deleted | The first submission finished the eviction without losing the indexed delta. | Same result: exactly four indexed archives, no partial victim or pending plan. |

An expired write used to return before the reserved stage was cleared. It now
clears that slot without creating a new one, keeping its ownership marker
until the payload has been removed. It does not discover or sweep unrelated
numeric directories.

The [before/after Linux records](fixtures/gewyvern_product_udp_expired_only_linux_x86_64_20261127.json)
include both baselines and three fresh fixed trials per branch. After each
expired submission the index and latest tree hashes stayed unchanged; the
indexed delta file opened and matched the inline delta and its timestamp
pair. File identities and modification times for the index, referenced delta,
latest metadata and latest export also stayed unchanged. Each writer's own
terminal export was readable. No newer terminal committed during recovery.

To repeat, run the ignored `production_capture_expired_only_reclaim` and
`production_capture_expired_only_prune` tests on a privileged Linux host
with BPF, cgroup v2 and fanotify. Set `GEWY_EXPIRED_RECLAIM_OUT` or
`GEWY_EXPIRED_PRUNE_OUT`, respectively, to a fresh absolute directory.

### Expired writer interrupted during cleanup

The [unprivileged Linux regression](../src/data_api/persistence/interrupted_cleanup.rs)
uses the actual snapshot publisher with a synthetic two-entry shelf (300,
200), a foreign directory (50) and only expired submissions (100). One
child receives `SIGKILL` after removing one of two staging files. The next
receives `SIGKILL` after unlinking the ownership marker, before removing the
empty directory. Two more submissions finish cleanup and check idempotence.
The test checks file bytes and inode identities outside the stage after
each child, including the index, the referenced backfill delta and latest.

```sh
cargo test --locked -p gewyvern --bin gewyvern data_api::persistence::interrupted_cleanup::
```

This passed on x86_64 Linux in Codex Cloud, including ten additional
repetitions. It exercises the filesystem and process death, not collector
attachment, a machine power cut or a shared filesystem. The privileged
records above do not cover these two additional interruption points.

## A Second Crash During Late-Terminal Recovery

Six fresh Linux 7.0.0-44 x86_64 trials repeated the index-switch cuts below,
then killed the replacement collector during recovery. A third process used
the same cgroup, API socket and output paths, consumed real UDP traffic and
stopped cleanly. The second kill was gated on a filesystem operation, not a timer.

| Second kill | Disk immediately after the kill and while the third run was collecting |
| --- | --- |
| Uncommitted late archive moved back to staging; old eviction plan not yet discarded | Four indexed numeric archives plus one staging tree. All 70 protocol summaries in the still-indexed oldest archive survived. The old index and its original delta remained readable. |
| Committed eviction in progress, with the victim's identity file still present | Four indexed archives plus one partially deleted numeric directory. In all three trials 69 of its 70 protocol summaries remained. The index still pointed to the late archive's head-delta file. |

Neither crash changed the latest tree or any then-indexed archive. The middle
collector's own terminal capture was readable but never appeared in history.
Only the third process's terminal commit advanced latest. In all six cases
there were then four indexed directories, a readable new head delta and no
staging tree, unindexed archive or pending journal. No runtime fix was needed.
This is same-host process-crash evidence, not power-loss qualification.

To reproduce, set `GEWY_REPLAY_RECLAIM_OUT` or `GEWY_REPLAY_PRUNE_OUT` to a
new absolute directory and run the corresponding ignored
`production_capture_backfill_reclaim_replay_killed` or
`production_capture_backfill_prune_replay_killed` case with root, BPF,
cgroup v2 and fanotify. The [six Linux summaries](fixtures/gewyvern_product_udp_backfill_replay_linux_x86_64_20261127.json)
bind the measurements to the executed binaries. A separate filesystem unit
test models the earlier interval after the reclaim rename but **before**
the intent unlink; that narrower interval was not the live kill point.

## Interrupted Late Terminal On Either Side Of The Index Switch

On Linux 7.0.0-44 x86_64, two real UDP collectors finished in reverse
timestamp order on the same shelf. The committed head kept four entries;
the delayed collector requested one. With fanotify holding an actual file
open, we killed only the delayed process and restarted it on its original
paths, cgroup and sockets. Each cut ran three times on fresh shelves.

| SIGKILL boundary | Committed view while down and after restart | At the next clean terminal publication |
| --- | --- | --- |
| Late archive's head-delta file renamed, old index still active | Old index bytes unchanged; pointer still reads the head's original delta. | Uncommitted late archive gone; fresh run, original head and two newest seeds retained. |
| New index active, first victim not yet deleted | Late run listed second; pointer reads its new head/late delta. | Late archive and its sidecar survive unchanged; fresh run, original head, late run and newest seed retained. |

All six runs had four indexed entries and five numeric directories in the
interrupted state. Starting the replacement and consuming real traffic did
not itself replay eviction. Its next terminal publication left exactly four
indexed directories, no staging tree or journals, and a readable fresh/head
delta. Until that publication the latest tree was byte-for-byte unchanged;
the original head archive stayed unchanged throughout. No product fix was
needed. This tests process death, not lost filesystem writes or power failure.

To reproduce, run the ignored `production_capture_backfill_before_index_restart`
and `production_capture_backfill_after_index_restart` Linux tests under the
same prerequisites as below; set `GEWY_BACKFILL_PRE_OUT` and
`GEWY_BACKFILL_POST_OUT` to fresh absolute paths. The [six measured
summaries](fixtures/gewyvern_product_udp_backfill_interruption_linux_x86_64_20261127.json)
record run IDs, archive order, index and delta hashes, and binary fingerprints.

## Two Collectors Commit In Reverse Timestamp Order

Two real Linux UDP collectors shared an isolated API shelf but used different
cgroups, ports, APIs and capture outputs. With three seed runs already present,
the test held the older terminal at the opening of the writer lock, **after**
reading its stopped status and timestamp over its own HTTP API. The newer run
committed first; only then did the older process resume. No clock was changed.

| Older writer limit / head limit | Before fix | After fix (three trials each) |
| --- | --- | --- |
| 1 / 4 | Latest went backwards; only the newer archive remained. | Latest stays newer; the index and disk hold newer, older, then the two newest seeds. |
| 4 / 1 | Latest went backwards; the index grew to two entries. | Latest stays newer; the index is byte-for-byte unchanged and only the newer archive remains. |

In all six fixed runs, both processes exited successfully, both cgroups
detached, and the newer run's latest tree and archive retained their original
SHA-256s. The older collector's own terminal export remained readable even
when it fell outside retention. See the [Linux run summaries](fixtures/gewyvern_product_udp_terminal_order_linux_x86_64_20261127.json).

To repeat, build the `production_capture_linux_tdd` test binary with all
features and run its ignored `production_capture_late_terminal_fits` and
`production_capture_late_terminal_outside_limit` cases on a privileged Linux
host with BPF, cgroup v2 and fanotify. Set `GEWY_ORDER_KEEP_OUT` or
`GEWY_ORDER_FULL_OUT`, respectively, to a new absolute directory. These are
same-host cooperative writers, not a shared-storage or cross-host guarantee.

## Two Writers, One History Timestamp

On Linux 7.0.0-44 x86_64, two unprivileged processes published distinct
snapshots through the production persistence function. Both proposed the same
millisecond; one requested retention one and the other four. Before the fix,
the loser got `history timestamp already exists` but its summary was visible in
`latest`. The index and the numeric archive still belonged to the winner.

The writer now recovers pending work and checks the destination under the shelf
lock **before** replacing latest files. In six fresh Linux runs (three wins per
writer), the winner's metadata, export, summary and protocol delta matched its
archive; the loser's policy did not alter the index. A third, later publication
then succeeded. A lock timeout is a separate refusal, not evidence of a
timestamp collision.

Reproduce without root, traffic or eBPF:

```sh
cargo test --locked -p gewyvern --bin gewyvern same_millisecond_writers_leave_only_the_winner_visible -- --nocapture
```

The inputs are synthetic snapshots, not two live UDP runs. This does not make
latest and history a single crash-atomic transaction, define ordering across
clocks, or authorize sharing state/output paths between deployed collectors.

## `2026-11-27` Reconfigured History Reported A Limit Not Yet Committed

After an interrupted shrink from five to two, the CLI text view immediately
reported the reader's new limit (four or one); JSON still correctly reported
two. [Native recovery tests](production-udp-offload-service.md#changing-retention-between-evictions)
show that the old plan did not delete either indexed run. Both views now
report the committed limit; text labels a different local setting separately.

## `2026-11-27` Committed History Survived A Prune Crash But Retired Trees Accumulated

At retention two, killing the Linux collector *after* the index switched and
*during* old-file removal preserved both visible archives but stranded a new
partial tree on every rotation. The [prune recovery proof](production-udp-offload-service.md#interrupted-prune-after-index-replacement)
now verifies bounded residue, same-victim retry and exactly two physical
archives after a clean stop.

## `2026-11-27` A Full History Index Did Not Bound Disk Use After Repeated Kills

At retention two, three pre-index kills left three unindexed complete archives.
A later clean stop still left five numeric directories for two listed entries.
The [native repeat test](production-udp-offload-service.md#repeated-interruption-at-the-retention-limit)
now observes at most one in-flight archive between attempts and exactly two
after normal rotation, without changing either indexed seed during interruption.

## `2026-11-27` Interrupted History Could Report Protocols As Removed

After latest export publication, SIGKILL during history-tree construction left
text history counting a partial numeric directory and reporting spurious protocol
removals; the JSON index still listed only the seed. [Three native repetitions](production-udp-offload-service.md#interrupted-history-publication)
verify the fixed text/JSON views and fresh HTTP run identity on same-path restart.

## `2026-11-27` An Older API Terminal Is Not A Receipt For A Failed Run

With both CLI outputs and the API archive read-only, the last JSON error used
to omit the archive failure. The [native check](production-udp-offload-service.md#api-state-and-both-cli-outputs-read-only)
confirms the extra diagnostic without changing the primary exit code. On both
address families the history stayed at one genuine entry through failure and
gained only the newly restarted run after a clean stop.

## `2026-11-27` Read-Only Capture Files Can Outlive Their Collector

With both outputs on a read-only mount, the CLI reported export failure but
silently lost the final status write error. The [dual-output repair check](production-udp-offload-service.md#both-outputs-read-only)
verifies both diagnostics at exit 1, unchanged last-good files and clean
same-path restart across eight native Linux cases. Only cases with separate
writable API state preserved a terminal failure snapshot.

## `2026-11-27` Broken Status Destination Must Not Announce Success

The CLI could fail a status write but leave a running/stopped export, or erase
the last reply while correcting the API snapshot. The [fault and repair test](production-udp-offload-service.md#status-write-failure-and-repair)
now verifies the failed export, single API history entry, original error code
and a fresh same-socket restart across eight Linux combinations.

## `2026-11-27` A Forced Stop Preserves Only The Last Published Window

In [six private-veth runs](production-udp-offload-service.md#forced-stop-with-an-occupied-ring),
SIGKILL left both status and export unchanged with nine received group members
still pending. Real UDP exchanges succeeded both while the reader was paused and
while it was absent. Neither appeared in the restarted run, which reused the same
sockets, cgroup and output paths but retained only the five new observations.

## `2026-11-27` Graceful Stop Drains Queued UDP Before Expiry

In [six native runs](production-udp-offload-service.md#graceful-shutdown-with-an-occupied-ring),
the service received SIGTERM with a partial group reserved and 17 more records
queued. The last export retained the ordinary reply exactly once; all prior
loss remained accounted for at exit 3. A fresh collector on the original
sockets then retained all 22 new observations and exited 0.

## `2026-11-27` Ring Loss And Userspace Refusal Remain Distinguishable

Three [mixed-pressure runs](production-udp-offload-service.md#mixed-ring-and-budget-pressure)
on Linux 7.0.0-44-generic ended with 2,004 matched, 1,758 ring drops, 246
received and 168 retained. Scheduling changed the split between budget refusals
and idle-expired members (57/21, 63/15, 55/23), not their sum. All nine cycles
recovered on their original sockets without publishing incomplete groups or
clearing the loss flag. This is forced observation loss, not network loss.

## `2026-11-20` Multi-CPU Ring Loss Keeps Partial Groups Out And Recovery Honest

Three fresh CLI runs each perform three pressure/expiry/recovery cycles using
four pinned dual-stack peer pairs and the same sockets. A paused 4 KiB ring first
holds eight ordinary records, then receives a concurrent 544-observation burst.
Only 17 records fit; no full 16-segment pressure group can fit in the remaining
nine slots. Each cycle retains the ordinary prelude, expires nine received
partial members without new traffic, then captures all four lanes' minimum
two-segment recovery groups. Actual native I/O, GRO metadata, packet prefixes,
namespace/cookie identity, complete group membership and replay are checked.

Every final snapshot reconciles 1,800 matched = 1,605 ring-dropped + 195 received
and 195 received = 168 retained + 27 decode-rejected. Other rejection and
userspace-budget counters stay zero. Recovery does not clear `incomplete`:
all runs correctly exit 3. The native 822 logical request datagrams and 78
replies succeed; only observation was deliberately impaired. Idle expiry is
published in about 2.55..2.57 seconds, including the 600 ms cadence.

The [dated proof](production-udp-offload-service.md#multi-cpu-ring-loss-and-recovery)
binds 23 matching local/remote inputs and both binaries. Offline checks rebuild
every retained packet and native payload digest, verify counter conservation and
refuse six kinds of fabricated completion/recovery. An initial test-helper probe
incorrectly passed two namespaces to a single-namespace packet audit; it is
retained separately and excluded. The fix verifies each peer independently before
reconciling the whole capture. No production defect was found or maturity raised.
Raw evidence remains on Linux under `20261120-udp-offload-multicpu-pressure`.
This is a paced failure-path check, not a measured production loss rate or peak
performance, physical-NIC or cross-kernel qualification.
The root library/CLI, protocol, export, evidence and status selection passes 2,166
regular tests. The original lossless multi-CPU/window scenario passes again with
the shared worker, as do formal CLI lifecycle/loss recovery and real socket
provenance import. Strict all-target/all-feature Clippy, workspace formatting and
diff checks pass; owned cgroups and network namespaces are removed.

## `2026-11-20` Real Multi-CPU Offload Groups Survive Interleaving And Publication

Four private dual-stack veth pairs use eight pinned workers and overlapping native
client intervals. Actual request/reply egress CPU IDs match affinity, while native
GRO ancillary data and full request/reply payloads are independently checked.
Each accepted run publishes 528 complete groups and 8,784 facts across forced
512-record consume boundaries, followed by same-socket short-group recovery.
Three fresh final runs all exit 0 with complete accounting and no loss/rejection.

The runs observe 358/258/188 groups with interleaved members and 22/13/12 descents
in group-ID first-arrival order. All 16 boundary windows in each run have pending
members; maxima are 40/40/8. No group is split across exports or duplicated.
A separate deterministic tail-first/permuted-order regression keeps all 10,240
members across 5,120 groups, including history rollover and publication between
completions, without relying on scheduler timing.

An initial probe found a test-controller race, not missing collector accounting:
the first observed window held 510 facts at received=3,776/retained=3,774; by the
next read, an empty publication had replaced the 34-fact completion window while
received=retained=3,808. The controller now freezes immediately after reading the
publication, before replay/checks, and uses a 600 ms cadence. Prior probes remain
excluded from accepted evidence. Latest-window output is still not a durable
history queue; no backfill or archive guarantee is implied.

The [source-bound proof](production-udp-offload-service.md#multi-cpu-interleaving)
records all fact IDs/window ownership and exact native/hash oracles, plus six
negative evidence controls. Raw data stays on Linux under
`20261120-udp-offload-concurrent`. This is paced single-host correctness, not peak
throughput, exhaustive contention or older-kernel/physical-NIC qualification.
No production behavior or status maturity was changed this round.
The root library/CLI, protocol, export, evidence and status selection passes 2,164
regular tests. The formal CLI lifecycle/loss recovery and real socket provenance
import pass again after the multi-CPU runs. Strict all-target/all-feature Clippy,
workspace formatting and diff checks pass; test cgroups and namespaces are clean.

## `2026-11-20` One CLI Run Crosses Multiple Offload History Windows

Three fresh dual-stack native runs each retain 51,268 observations from 10,244
GSO/GRO groups in one CLI process. All 129 nonempty publications match independent
per-peer packet oracles and replay, with unique payload/fact IDs and contiguous
group IDs. Native full-payload hashes and GRO ancillary metadata match in every
block. Both 4,096 and 8,192 history boundaries are crossed before a final complete
16-segment recovery block. Every run exits 0 with complete final accounting and
zero kernel loss, userspace drop or decode rejection.

A fixed-time in-memory regression separately advances 12,289 IDs, retires three
pending groups in different history cycles and refuses their late tails. It
directly checks the 4,096-ID map bound, reservation/deadline release and received-
only rejection accounting. The real CLI test does not introspect that map.

The approximately one-minute paced runs sample RSS at 46,384..51,048 KiB overall,
with no observed monotonic growth. Collector user+system CPU at the final sample
is 18.13..19.04 seconds, excluding workload-side BPF work. Deliberate pauses,
unoptimized binaries and single-host veth traffic make this a reliability check,
not a throughput benchmark, long soak or proof of leak freedom.

No new production defect was found. The [history proof](production-udp-offload-service.md#aggregate-history-rollover)
binds 21 matching local/remote inputs and both executed binaries, stores one full
compact run plus three raw-summary hashes, and keeps raw exports on Linux under
`20261120-udp-offload-history`. Status records evidence without maturity promotion.
The root library/CLI, protocol, export, evidence and status selection passes 2,161
regular tests. Fresh window/budget/SIGKILL, IPv6 idle-expiry, full CLI lifecycle
and real socket provenance-import regressions also pass. Final evidence/status
rechecks, strict all-target/all-feature Clippy, workspace formatting and diff
checks pass; owned test cgroups and network namespaces are removed.

## `2026-11-20` Idle Offload Expiry Releases Capacity Without New Traffic

The real CLI now has a dual-stack service check for a nine-member partial group
held across empty publications. Before its fixed two-second expiry, a full
16-segment probe is atomically budget-rejected. Without new traffic or a stop
signal, idle polling rejects the nine received partial members and releases the
reservation. Fresh complete 16- and 4-segment groups then succeed on the same
socket. IPv4 and IPv6 each pass three final repetitions, with actual native GRO
metadata/full-payload checks and exact captured packet/replay oracles.

Each run finishes at 64 matched, 8 ring-dropped, 56 received, 31 retained,
16 userspace-dropped and 9 decode-rejected. The partial and budget-refused groups
never appear in published facts. Recovery remains incomplete and exits 3;
it cannot undo the earlier loss. Idle timeout publication was observed about
2.16..2.24 seconds after the first partial publication, including the 200 ms
publication cadence, rather than being triggered by final shutdown.

The empty-window path also had avoidable full-capacity Vec allocation/release
on every `take_facts()`. It now keeps the ready buffer and returns an unallocated
empty vector. Both new regressions fail before the change and pass after it,
covering three capacities and preserving pending reservations/deadlines. This
removes that allocation churn, not all service allocations or measured CPU/RSS.

Fresh cross-window/budget/SIGKILL and collector lifecycle regressions pass with
the optimized producer/collector binary. The [idle-expiry proof](production-udp-offload-service.md#idle-expiry-and-capacity-recovery)
binds 20 matching local/remote inputs and actual binaries. Raw evidence remains
under Linux `20261120-udp-offload-expiry`; no status maturity is promoted.
The root library/CLI, protocol, export and status selection plus new evidence
checks pass 2,158 regular tests. Real socket provenance import, strict
all-target/all-feature Clippy, workspace formatting and diff checks also pass.

## `2026-11-20` Real Offload Groups Survive Windows And Refuse Budget Tails

The formal CLI now has a native service regression that pauses after a verified
idle-loop boundary, queues 544 real GSO/GRO hook records and splits consumption
at record 512, two members into a 16-segment group. At capacity 528, publications
contain 510 then 34 facts, retaining the group intact. At capacity 512, they
contain 510 then 18: all 16 members stay budget-rejected even after capacity is
freed. A later 20-record recovery window succeeds in both cases. Terminal totals
are 564 retained without loss, or 548 retained plus 16 userspace drops; neither
case has kernel ring loss, unsupported observations or decode rejections.

The same persistent peer sockets then run through a separate collector's
SIGKILL, a complete downtime round and a fresh collector in the same output
directory. The old snapshot remains running/nonfinal; the new run ID admits only
20 new observations. Reused aggregate IDs do not import old or downtime traffic.
This is not a crash-flush or durable-window recovery claim.

Two capacities pass three fresh repetitions each. Every native request/reply is
byte-checked with actual GRO ancillary metadata; published windows check exact
packet multisets, complete groups and replay. Initial probing exposed a test
race when pausing on startup status before the window clock began. The controller
now confirms an idle main-loop syscall after a real publication; failed probes
are retained separately and excluded from the accepted proof.

No production defect was found in these scenarios. The [service proof](production-udp-offload-service.md)
binds 18 matching local/remote source inputs and both executed binaries. Raw
evidence remains under Linux `20261120-udp-offload-service`; no Mac build cache
or status-maturity promotion was added.
The root library/CLI, protocol, export and status selection plus the new evidence
checks pass 2,154 regular tests. Real loopback provenance import also passes;
strict all-target/all-feature Clippy, workspace formatting and diff checks pass.

## `2026-11-20` Production UDP L4 Offload Normalizes Bounded Whole Groups

The production BPF producer now emits private ABI-v2 records and uses the existing
whole-group staging/codec/runtime path. Read-only CO-RE access confirms exact
`SKB_GSO_UDP_L4` before splitting; size/count alone is not trusted. Groups are
bounded to 16 segments, have non-reused atomic run-local IDs, retain short tails
and carry aggregate provenance rather than invented wire timestamps. Other
offload types and unavailable capabilities remain explicit rejection boundaries.

Seven fresh dual-stack native CLI cases pass on Linux x86_64 with isolated
veth namespaces. Four- and sixteen-segment runs retain 36/84 facts with no loss
in both GSO-only and GSO+GRO modes. Seventeen-segment runs retain 54/20 ordinary
facts, reject 2/4 aggregates and correctly exit 3. Native workers independently
verify actual segmentation, full payload bytes and GRO ancillary metadata.
Exports check every normalized index/prefix/length, hook identity and replay.

The paused-reader/4 KiB ring case leaves only nine members of the first group.
None is published: final counters are 84 matched, 59 ring-dropped, 25 received,
16 retained and 9 decode-rejected. Baseline and same-socket recovery remain
intact. Fresh service-window, ring/budget loss, SIGKILL detachment, output/scope
failure and restart regressions also pass with this producer.

The [normalization proof](production-udp-offload.md#bounded-normalization-proof)
binds the actual product/test binaries and 16 matching local/remote source inputs.
Raw evidence stays under Linux `20261120-udp-normalization`; no Mac build cache
is created. This is not physical-NIC, older-kernel, tunnel or multi-host evidence,
and no release artifact or status maturity is promoted. Earlier entries below
describe the preceding provenance/rejection-only stages, not current ABI limits.
The root-package library/CLI, protocol, export and status selection plus new
evidence regressions pass 2,152 regular tests; strict all-target/all-feature
Clippy and formatting pass. The no-CO-RE conservative BPF variant also compiles
and loads without attachment on this same host, then removes its temporary pins.

## `2026-11-20` Whole Offload Groups Stay Intact Across Publication Windows

The production collector now uses a bounded fact buffer that reserves a whole
normalized group's slots before admission, holds incomplete groups across
windows, and publishes only complete groups. Duplicate/conflicting records,
fixed two-second expiry, ID-window retirement and shutdown release reservations
with explicit received-record accounting. The recent-ID window is 4096 values,
not an unbounded lifetime cache; retired groups cannot be reopened by late tails.

Runtime views and exports exclude all observed members of bad groups and retain
structured incomplete/duplicate/conflict rejections. A nonconsuming snapshot
does not destroy pending input, so a later complete group can become analyzable.
Bundle import and Rust replay independently enforce completeness, hook-identity
consistency and unambiguous normalized fact IDs across the entire bundle.
Filtering just a short tail cannot publish the remainder as a complete group,
and replay cannot hide newly filtered normalized records behind old summaries.

Ten buffer tests exercise ordering, cross-window holds, reservations, timeout,
poisoned groups, 2/16-segment masks, ID retirement, shutdown and counter
conservation. Eighteen source/group contract tests pass, including real socket
import. The final root library/CLI, protocol, export and status selection passes
2,149 regular tests; socket import is also run explicitly, as are the three
privileged lifecycle/GSO/GRO tests. Format and all-target/all-feature Clippy with
warnings denied pass.

Fresh real CLI lifecycle tests retain 800 service observations, account for
ring overflow and a 1-record userspace budget, detach after SIGKILL/output/scope
failure, and successfully restart. Native GSO/GRO regression runs retain 28/20
ordinary records, reject 2/4 aggregates, exit 3 with truthful incomplete status,
and show no additional ring/userspace/decode loss. Recovery and cleanup pass.

The [whole-group contract](production-udp-offload.md#group-admission-and-replay)
is tested through deterministic normalized-record injection. The production BPF
ABI is still v1 and does **not** emit normalized groups yet: live tests above
prove preservation of its existing rejection policy, not completed offload
support. The next gate is the bounded kernel splitter/private event ABI and its
real normalized-traffic proof. Raw evidence is in the Linux directory
`20261120-udp-offload-groups`; no status maturity is promoted.

## `2026-11-20` UDP Segment Provenance Is Prepared, Not Yet Produced

The capture adapter, ledger, export/import codec and runtime now preserve a
bounded UDP aggregate-origin record: aggregate ID/length, segment size/index/count
and IP header length. The distinct `packet_meta_udp_segment_v1` wire tag prevents
legacy readers from silently erasing provenance. Ordinary `packet_meta` exports
remain unchanged. Record validation checks a maximum of 16 segments, short tails,
IP/UDP length limits, socket identity and all bounded-prefix aliases.

Eleven Linux contract tests pass, including real loopback socket import, malformed
metadata, narrowing/downgrade attempts and direct Rust replay. A development
regression reproduced a bypass where direct bundle replay could discard a new
invalid record and then restore old summaries; replay now validates provenance
before analysis. Shape validation is not producer authentication or aggregate
completeness, and it does not claim individual wire timestamps.

Fresh native GSO and GSO+GRO runs still retain 28/20 ordinary observations and
reject 2/4 aggregates with exit 3 and incomplete capture. Ring, userspace and
decode loss are zero; same-socket recovery, exact packet multisets, replay and
cleanup pass. These are regression runs of the existing rejection policy, not
evidence of production normalization. Raw outputs and test logs remain under
the Linux evidence directory `20261120-udp-offload-provenance`.

The final root-package library/CLI, protocol, export and status selection passes
2,132 regular tests. Loopback socket import and three privileged capture tests
are additionally run explicitly. The lifecycle test covers normal collection,
service windows, ring overflow/resume, userspace budgets, SIGKILL detachment,
output failure, scope removal and restart. Workspace formatting and root-package
all-target/all-feature Clippy with warnings denied pass. Nineteen selected
source-input hashes match the local worktree; these hashes are not a hermetic
build manifest or a release certification.

See the [prepared contract and remaining gates](production-udp-offload.md#prepared-segment-contract)
and `tests/udp_offload_provenance_tdd.rs`. The production BPF ABI remains v1.
Bounded kernel splitting and aggregate/window accounting are still required;
no production normalization or status-maturity promotion is claimed.

## `2026-11-20` GSO/GRO Aggregates No Longer Become False Complete UDP Facts

Real dual-stack `UDP_SEGMENT`/`UDP_GRO` traffic reproduced a product correctness
defect: aggregate buffers were accepted as normal single datagrams. Both modes
returned exit 0 and complete capture; GSO-only contained two invalid aggregate
facts and GSO+GRO four, with IP lengths 3117/3137. Native reads independently
verified four real datagrams or one GRO buffer with explicit segment metadata.

The BPF producer now checks offload metadata after selected-port filtering and
before normal datagram admission. It rejects aggregates as unsupported, keeps
valid packet observations and lets existing accounting publish incomplete status
and exit 3. It does not block or modify native traffic. Same-cgroup aggregates on
other UDP ports are neither recorded nor counted as selected unsupported traffic.

Six final runs retain 144 valid observations and explicitly reject 18 aggregate
hook observations. Native peers complete 120 request datagrams and 48 replies;
ordinary same-socket recovery, packet multisets, replay and cleanup pass. Fresh
IP-fragmentation, receive-pressure and collector-overflow/lifecycle regressions
pass with the repaired product binary. Before/after source and binary hashes
are retained; failed reproductions are excluded from accepted-run counts.

See [offload acceptance and limits](production-udp-offload.md) and the
[source-bound proof](fixtures/gewyvern_product_udp_offload_linux_x86_64_20261120.json).
This is a false-evidence repair, not implementation of GSO/GRO normalization or
a physical-NIC guarantee. Rejected counts are aggregates, not wire segments.
No schema, protocol count or status maturity is promoted.

## `2026-11-20` Ingress Observation Is Not Application Delivery

Three formal-CLI receive-pressure runs retain 864 exact observations for 408
native requests and 24 replies, including six partial-read acknowledgements.
Servers deliberately copy only 64 of 1024 bytes in the truncation phase. Native
`MSG_TRUNC`, original length and copied bytes agree; the collector independently
retains the full packet length and its bounded 128-byte prefix. Subsequent short
traffic remains correct on the same sockets.

During three paused-reader bursts, applications read 18 of 384 datagrams and
socket queues drop 366. Per-namespace `RcvbufErrors` and socket-specific
`SO_RXQ_OVFL` on recovery agree exactly. The formal collector observes all burst
ingress before queue rejection and reports no collector loss. Thus even a real
ingress fact is not proof that an application received or fully copied a packet.

No product defect was reproduced. Native send-error and collector-overflow/
lifecycle regressions pass again. The compact evidence keeps packet-oracle
digests that ordinary tests reconstruct, while full exports stay on Linux.
The initial passed development run is excluded from final counts; final runs
also require exact native UDP read/send/error counters and reject other errors.

See [receive-pressure acceptance](production-udp-receive-pressure.md) and the
[source-bound proof](fixtures/gewyvern_product_udp_pressure_linux_x86_64_20261120.json).
This does not add automatic socket-drop classification, application-delivery
proof, a full-payload archive, sustained-load certification or a maturity claim.

## `2026-11-20` Send Failures Do Not Become Fabricated UDP Observations

Three native dual-stack runs exercise local MTU rejection, remote port refusal
and recovery through the formal CLI. Across 30 send attempts, six 4096-byte
datagrams fail locally with `EMSGSIZE`, six requests reach closed UDP ports and
return `ECONNREFUSED`, and 18 exchanges succeed. Twelve independent native
error-queue entries retain the actual origin, type/code, MTU or quoted payload
and destination. The same client socket cookies survive both failure types;
server rebinds receive new cookies without merging namespace identities.

The exact 78 retained observations match native I/O: no fact for rejected local
sends, and only client egress for remote refusals. No invented server ingress,
recorded collector loss or product defect was found. Fresh fragmentation,
selected-port TC loss and collector-overflow/lifecycle regressions also pass.
The nonprivileged namespace oracle now accepts multiple observed socket
generations while rejecting duplicates, zero, unobserved cookies and merged
identities. Evidence tests reject fabricated delivery and stale identities.

See [error/recovery acceptance](production-udp-network.md#send-errors-and-socket-recovery)
and the [source-bound proof](fixtures/gewyvern_product_udp_errors_linux_x86_64_20261120.json).
Native error queues establish fixture behavior, not product ICMP support.
No routed PMTU, ICMP-blackhole, physical-path, release-artifact or maturity claim
is made. The first passed development run is excluded from the three final runs.

## `2026-11-20` Formal UDP Capture Preserves Copies And Reordered Delivery

Three final dual-stack netem runs retain 672 observations for 144 application
requests and 192 response deliveries. The four-packet bursts exercise 120-ms
response delay, 100% request copies, 100% response copies, deterministic request
reordering and same-socket recovery. Live selected-port flower classifiers and
bounded netem queues are checked, including exact transmitted counts and no
queue drops/backlog. Captured bytes and multiplicities match native I/O; copies
are not swallowed or attributed as extra sends at the wrong endpoint.

Each socket/direction's captured order also matches native I/O. Both families
observe `1, 3, 0, 2` during reordering; the normal recovery burst returns to
`0, 1, 2, 3`. The delayed first replies exceed the fixture's 100-ms lower bound.
This is an observed deterministic injection, not a general latency benchmark
or a global order guarantee across sockets, CPUs, windows or hosts.

No product defect was reproduced. The existing loss/recovery and genuinely
fragmented MTU tests pass fresh regressions after sharing the controlled-worker
entrypoint. The initial passed development run is not counted among the three
final runs with stricter classifier and queue-configuration assertions.

See [netem acceptance](production-udp-network.md#delay-duplication-and-reordering)
and the [source-bound proof](fixtures/gewyvern_product_udp_netem_linux_x86_64_20261120.json).
No transaction de-duplication, automatic network-cause classifier, random jitter,
congestion, physical-link or sustained-load claim is made. No protocol count or
status maturity is promoted.

## `2026-11-20` Network Loss Stays Distinct From Collector Loss

Three final formal-CLI runs use private MTU-1500 veth peers with deterministic
IPv4/IPv6 request and response drops. Across 30 requests, 18 exchanges succeed
and 12 client receives time out. TC reports exactly 12 selected-port drops;
96 retained packet observations match independent native I/O. The same sockets
recover after each rule is removed, with no invented client reception. Capture
counters remain complete and loss-free: all observations reaching the selected
hooks were delivered, despite actual downstream network loss.

No product defect was reproduced. The test first needed longer normal receive
deadlines for fresh-neighbor resolution, then correction to the host's actual
flat TC JSON statistics layout. Failed fixture attempts are retained separately,
not counted as accepted runs. Shared native namespace/socket setup also passes
the earlier unfragmented and genuinely fragmented network regression. A fresh
nine-scenario collector lifecycle regression still marks intentional ring and
user-budget losses incomplete, keeping the two failure categories separate.

See [network loss acceptance](production-udp-network.md#network-loss-and-recovery)
and the [source-bound proof](fixtures/gewyvern_product_udp_network_loss_linux_x86_64_20261120.json).
The test oracle, not an automatic product classifier, establishes the TC drop
location. No random loss, reordering, congestion, physical-network or general
root-cause claim is made. No protocol count or status maturity is promoted.

## `2026-11-20` Formal UDP Capture Crosses Private Namespace And MTU Boundaries

Three final runs on kernel 7.0.0-43-generic passed six actual CLI captures over
private MTU-1500 veth pairs: 90 native request/reply exchanges produce 360 retained
observations without recorded loss. Client/server sockets share one cgroup but
live in different network namespaces. Even with interface index 2 on both ends,
their run-local namespace identities stay separate. Cookies, ports, direction,
lengths, bounded prefixes and cached short-byte absence match native peer I/O.

The oversized phase actually creates 276 IPv4 and 282 IPv6 fragments across
the three runs, with 18 successful reassemblies per family and no reported
fragmentation/reassembly failures. The product observes datagrams at cgroup
hooks, not raw fragments. The following short/empty traffic remains correct.
144 observations exceed the 128-byte payload cap and are explicitly prefix-only.

No new product defect was reproduced; the product binary is unchanged. An
initial fixture attempt failed because `ip netns exec` remounted sysfs and hid
the selected cgroup path. Workers now use native thread-local `setns` and read
thread-local network counters. Failed/development attempts are not accepted
final runs. The previous loopback boundary campaign also passes a fresh regression.

See [network acceptance](production-udp-network.md) and the
[source-bound proof](fixtures/gewyvern_product_udp_network_linux_x86_64_20261120.json).
This is one host with private links, not physical-network, missing/malicious
fragment, arbitrary IPv6 extension, checksum, GSO/GRO or high-load acceptance.
It does not add product-owned reassembly or stable namespace IDs.

## `2026-11-20` Formal UDP Capture Preserves Packet And Socket Boundaries

Three final runs on the same physical host, now running kernel 7.0.0-43-generic,
passed 12 independent formal CLI captures. Native IPv4/IPv6 peers completed 360
selected request/reply exchanges and produced 720 retained observations without
recorded loss. Connected clients, unconnected clients, descendant cgroups and
bound unconnected servers all preserve socket identity, local/remote ports,
direction, full IP length and the actually captured prefix. The three client
modes also exclude 36 real outside-scope/wrong-port exchanges across the runs.

The sequence spans empty payloads through 60,000 bytes, then immediately returns
to one byte, empty, and a normal short message. Short/empty cached byte fields
remain absent instead of retaining earlier data. Exactly 240 observations have
payloads longer than the 128-byte prefix: their length and prefix are checked,
but full-payload capture is explicitly not claimed. Native full-I/O hashes are
an independent oracle, not invented captured bytes.

The existing lifecycle/loss test also passed its nine scenarios on this kernel:
normal API publication, duplicate-scope rejection, intentional ring overflow
and recovery, user-budget loss, graceful/forced stop, output failure, removed
scope and fresh restart. The deliberate loss phases remain incomplete and
return exit 3; the kernel/user counters reconcile. No new product capture defect
was reproduced, and the product binary is unchanged from the earlier protocol
campaign. The earlier November 13 development runs are not counted as final
results for the strengthened sequence or the newer kernel.

See [packet/socket boundaries](production-udp-boundaries.md) and the
[source-bound proof](fixtures/gewyvern_product_udp_boundaries_linux_x86_64_20261120.json).
This is bounded direct loopback UDP on one host, not physical-interface,
fragmentation, GSO/GRO, throughput, full-payload archival or minimum-kernel
certification. No release artifact or status maturity is promoted.

## `2026-11-13` Formal CLI Reaches Real SNMP, NTP And STUN Targets

Three accepted runs per protocol drive the actual CLI against private Net-SNMP,
chrony and coturn targets. Across 33 independent package captures, 189 selected
queries produce 345 retained packet facts, with no recorded loss. All 33 expected
timeouts are followed by successful reuse. Full bounded packet payloads match
independent client I/O; outside-cgroup neighbors remain excluded, final counters
reconcile, hooks detach, and exports replay without replacing kernel facts.

SNMP covers GET/GETNEXT/GETBULK, variable-length request IDs, noSuchObject and a
wrong-community timeout. Response phases remain generic candidates, not proof of
successful correlated MIB operations. NTP covers v3/v4 against unsynchronised
and local-reference chrony configurations. Only the latter admits the sync
time-reply phase; both configurations prohibit host clock control. STUN covers
Binding success with the actual mapped address, a 420 unknown-attribute error,
optional padding and short-request timeout. Short NTP/STUN messages remain raw
packet evidence without satisfying complete-request phases.

No new product capture defect was reproduced in these bounded runs. The change
adds repeatable formal-entrypoint coverage and shares the earlier DNS CLI
lifecycle/byte oracle rather than introducing another producer. A negative unit
test rejects missing, foreign, mutated and false-positive phase evidence.
Fresh validation-only SNMP/NTP/STUN runs and formal IPv4/IPv6 DNS regressions
also pass after the shared-lifecycle extraction. The server container, network
and volume inventories exactly match the pre-test baseline.

See [production management UDP checks](production-management-udp-field.md) and
the [source-bound proof](fixtures/gewyvern_product_management_udp_linux_x86_64_20261113.json).
The scope is small IPv4 UDP messages on one host/kernel. This is not SNMPv3,
full protocol parsing, time accuracy/discipline, TURN/NAT/ICE, authentication,
product transaction correlation, vulnerability detection or a load benchmark.
No protocol-count, release-artifact or status-maturity promotion is claimed.

## `2026-11-13` Formal CLI Collects Real Dual-Stack CoreDNS Traffic

The formal product collector now has a repeatable real-target acceptance path,
separate from the validation-only UDP producer. Three IPv4 and three IPv6-only
campaigns start the actual CLI independently for both DNS packages: 12 captures,
120 selected queries and 252 retained packet observations. All captured payloads
match independent native client I/O, including extra server replies. Four error
codes, TC/non-TC replies, bounded timeout followed by successful reuse, same-ID
socket separation, an outside-cgroup neighbor and export/replay passed without
recorded capture loss. Hooks detach between packages; target resources are owned
and removed. Both earlier DNS validation modes also pass fresh regressions.

The initial run exposed an incorrect target assumption, not a capture defect:
the pinned CoreDNS 1.15.0 `erratic truncate 1` endpoint alternates TC and non-TC
responses across queries. Its non-TC response carries `192.0.2.53`, unlike the
ordinary fixture answer `192.0.2.7`. The driver now checks consecutive TC/non-TC
queries for every package and gives the question, actual reply and elapsed time
on mismatch. It does not restart the target between packages to mask this state.
The initial failed attempts are not included among the six accepted runs.

See [production DNS acceptance](production-dns-field.md) and the
[source-bound Linux proof](fixtures/gewyvern_product_dns_linux_x86_64_20261113.json).
This proves small direct UDP/DNS A-message evidence in bounded CLI sessions on
one host, not a general DNS parser, TCP fallback, encrypted DNS, cross-window
correlation, vulnerability detection or a sustained-load benchmark. No new
protocol package, release artifact or status maturity is claimed.

## `2026-11-13` Real Systemd Recovery Exposes A Restart-Limit Gap

The host manager now runs the generated capture unit unchanged from an owned,
temporary `/run/systemd/system` file. Actual TLS exports carry IPv4/IPv6 packet
facts. SIGKILL causes a new PID, invocation and capture run through automatic
restart. TLS certificate, output-path and cgroup-removal faults detach hooks;
after repair, the scheduled retry captures fresh traffic without a manual restart.

The campaign found a real service-policy gap: `RestartSec=2` combined with this
host's default five starts per ten seconds permitted ten successive retries of
a persistent invalid-certificate failure. Generated Linux units now set an
explicit 60-second start window and a five-start limit. The host journal confirms
retry refusal, the count stays fixed, and repair plus an owned `reset-failed` /
start restores capture. Accounted-loss exit 3 still stops without a restart loop;
the export remains incomplete rather than being relabelled loss-free.

The native test retains D-Bus unit references so successful exit metadata cannot
be garbage-collected before inspection. It checks rate-limit state, count and
journal together instead of assuming that every systemd version overwrites the
original `Result=exit-code` with `start-limit-hit`.

See [systemd recovery](systemd-udp-recovery.md) and the
[source-bound host proof](fixtures/gewyvern_systemd_udp_linux_x86_64_20261113.json).
The scope remains test-profile installations, unchanged generated units and
temporary host-manager starts. Native activation/boot enablement, reboot,
least-privilege deployment and sustained production load are separate gates.
No status maturity or release artifact is promoted by this bounded proof.

## `2026-11-13` Installed TLS Services Consume Real UDP Evidence

The native installer now accepts an explicit bounded UDP capture plan and binds
it into the private manifest/service generation. API-only installs retain their
old request shape. User-profile capture is refused rather than elevated. The
installed service reuses the CLI collector, validates its private runtime roots,
attaches before opening TLS and reports compact capture status in authenticated
health responses. Capture-enabled activation rejects an API-only health result
or a different scope/port. TLS startup failure releases already-attached hooks.

Three final physical-Linux runs of the actual installed generation executable
passed 24 scenario checks. Pinned-CA TLS exports carried real IPv4/IPv6 packet
facts with replay checks; missing/wrong tokens returned 403 and a wrong CA was
rejected. Immutable-plan replay, plan drift, foreign state roots, missing cgroups,
invalid TLS configuration, SIGTERM, SIGKILL/restart and output failure were
checked. Normal capture/restart retained 288 observations without recorded loss.
Three deliberate one-fact budgets accounted 189 dropped facts from 192 received,
and the native service preserved exit code 3. The generated unit treats that
code as an accounted stop, not a crash/restart loop.

See [installed UDP service](installed-udp-service.md) and the
[source-bound installed-service proof](fixtures/gewyvern_installed_udp_linux_x86_64_20261113.json).
The field driver used the isolated `test` installation profile and explicitly
started/restarted the installed executable. It did not execute systemd activation,
enable persistent units, reboot the host or test an automatic supervisor restart.
Those remain separate from the proven native request/TLS/collector path, as do
Leserpent deployment UI selection, least-privilege provisioning and sustained-load
measurements. No release artifact or status maturity is promoted by this proof.

## `2026-11-13` Production CLI Starts And Consumes Its Own UDP Collector

The explicit `--capture-cgroup` / `--capture-udp-port` path now owns actual
product BPF attachment and bounded consumption, including `--serve` and runtime
API publication. The native collector embeds its own source, reuses the product
packet adapter and never imports the validation collector. Its capability
registry reports only the real UDP packet hooks; unavailable route/lineage/QUIC
fragments stay unavailable. Capture metadata survives export/replay, with exact
decimal counters and rejection of false final accounting.

The [production lifecycle proof](fixtures/gewyvern_production_udp_linux_x86_64_20261113.json)
uses the actual product executable against independent native IPv4/IPv6
loopback peers. The minute-scale service check consumes 12,000 observations
without loss. Deliberately suspending the consumer with a 4KiB ring produces
measured kernel drops, then resumes successfully; a one-fact user budget
separately accounts 63 dropped facts out of 64. Both loss cases return exit 3,
not a false clean result. Graceful final counters reconcile exactly.

The campaign also checks API exports, same-scope exclusion, SIGTERM, SIGKILL
link release, output failure, cgroup removal, bounded idle shutdown and fresh
restart. SIGKILL cannot preserve final counters or pending facts. Output and
status paths cannot alias through parent-directory symlinks. Human-facing
reports identify actual kernel capture without inventing PID attribution.

The first sustained run also exposed unnecessary persistence work: each short
window copied the full API/report/protocol-catalog tree into history. The
32-entry retention bound prevented unbounded growth, but the minute-scale
case still left 147,528 KiB of history. Product capture now updates its live
API and atomic output/status during the run, saving a full API/history tree
only on terminal publication. The real service test requires zero running
history trees and exactly one final tree. Socket-ingest persistence is unchanged.
The same 12,000-observation service check then used 4,072 KiB of history
(about 97% less), plus 4,068 KiB for the latest full API tree; live collection
remained loss-free. This is a bounded disk-retention comparison, not a general
throughput or filesystem-write-volume benchmark.

See [live UDP capture](live-udp-capture.md) for deployment prerequisites and
limits. These are DNS-shaped peers, not a full DNS server or performance
benchmark. Independent windows are not persistent cross-batch transactions;
the final latest-window file may be empty. TCP, IPv6 extensions/fragments,
checksum validation, hour-scale production memory behavior, installed TLS
service/control-plane capture selection and least-privilege deployment remain
open. No release artifact or status maturity is promoted by this bounded proof.

## `2026-11-13` IPv6 Captured Facts Reach The Product CLI, Not An Automatic Collector

Three final-build Linux campaigns supplied 27 requests and 30 responses to
the product-owned UDP fact adapter. Each capture was then sent to separate
`gewyvern` processes over Unix, IPv4 loopback TCP and IPv6 loopback TCP, for
both DNS packages: 18 successful CLI sessions and 18 rejected-input/restart
checks. All 19 facts per session retained IPv6 EtherType, full packet length,
payload evidence and cookie separation. Default fragment plans, phase evidence,
advisory trust and export/replay passed without a test-only registry override.
Fresh IPv4 DNS, SNMP, NTP and STUN regressions passed through the same fact adapter.

The failure check reproduced a real bug: a malformed fact caused early return
before removing the owned Unix socket path. The three one-shot input entrypoints
now share cleanup on success, errors and panic unwinding, preserve the original
input error and check file identity before removal. Replacement files/sockets
are retained. This requires a trusted parent directory; it is not protection
against concurrent directory mutation, SIGKILL or host failure.

The earlier [source-bound product-input proof](fixtures/gewyvern_ipv6_product_ingest_linux_x86_64_20261113.json)
does **not** establish automatic production eBPF attachment. At that checkpoint
the CLI consumed external advisory facts; `LinuxProbeLoader` probes availability rather
than running a continuous producer. The bounded kernel fixture still owns
socket selection, cgroup lifetime and capture reconciliation. A reusable
`packet_capture` adapter now owns family/length/prefix conversion, but the
automatic, sustained production collector was an explicit next gate at this
checkpoint; the newer bounded product path is documented above.
IPv6 TCP **ingest transport** is proved here, not IPv6 TCP **packet capture**.

## `2026-11-13` IPv6 DNS Reuses The Existing Protocol Rules

Three fresh physical-Linux CoreDNS campaigns passed on distinct IPv6-only
unique-local /64 bridges. They produced 27 selected requests and 30 captured
responses, with three expected timeouts followed by recovery. FORMERR and
REFUSED each produced two real datagrams per exchange; both were retained,
not collapsed or shifted into the next query. Four error codes, TC, same-ID
socket isolation, three excluded neighbors, six package replays and three
post-cleanup HTTP captures passed with no reported capture loss.

The shared validation path previously assumed four-byte addresses, an IPv4
socket and IPv4 EtherType during fact reconstruction. It now explicitly admits
the address family, checks all 128 IPv6 address bits and preserves the complete
IP packet length and EtherType in runtime export/replay. The two DNS packages
did not change. Real IPv4 DNS, SNMP, NTP and STUN regressions also passed against
the same updated collector. This expands address-family coverage, not the count
of distinct wire-tested protocol packages.

See the [source-bound IPv6 DNS proof](fixtures/gewyvern_ipv6_dns_linux_x86_64_20261113.json).
The campaign sends A questions over IPv6, not AAAA questions. Only direct UDP
after the IPv6 base header is accepted; extension headers, fragments and
jumbograms remain outside this bounded capture, and checksum verification is
not claimed. Extension-header rejection has not had live fault injection here.
Public IPv6 routing, IPv6 TCP, other IPv6 protocol targets and throughput remain
separate gates. The runner does not edit host resolver, sysctl or Docker daemon
configuration; Docker manages the temporary bridge/firewall state. The evidence
does not exclude kernel reassembly before this hook.

## `2026-11-13` STUN Binding Rejects Short Prefixes And Separates Protocol Errors

Three fresh physical-Linux coturn campaigns passed: 18 selected requests, 15
responses, three expected two-byte timeouts, three subsequent recovery successes
and three unknown-required-attribute errors (420 with UNKNOWN-ATTRIBUTES 0x7777).
Nonzero optional-attribute padding, the same transaction ID on distinct sockets,
three excluded neighbors, six package replays and three post-cleanup HTTP
captures passed with no reported capture loss. Captured bytes matched the
independent native client's request and response hashes.

On the same capture the old two-byte rules falsely accepted the short request.
The Binding packages now require a contiguous 20..128-byte modern STUN envelope,
cookie, type, exact sampled length and complete padded TLVs. Success candidates
need a shaped XOR-MAPPED-ADDRESS; error candidates need ERROR-CODE. The first
recognized attribute occurrence wins. Generic Binding errors are now
`semantic_error/protocol_error`, not automatically access denial: the real 420
case is unsupported attribute negotiation, not failed authentication.

See the [source-bound STUN proof](fixtures/gewyvern_stun_linux_x86_64_20261113.json).
This private-bridge, STUN-only target proves neither public NAT traversal nor
ICE, TURN relay, authentication, FINGERPRINT verification or product transaction
correlation. The independent client correlates replies and validates the mapped
private address; packet-local product rules do not inherit that oracle.
IPv6 attribute shape has synthetic coverage only. Sparse collectors retain
unsupported-offset diagnostics; complete samples are explicit campaign inputs.

Including the main CLI binary in regression also exposed stale partial SMTP,
POP3, RTSP, SNMP, NTP and STUN fixtures, plus outdated STUN error and synthetic
SNMP module labels. These now carry explicit protocol messages and current
module semantics rather than weakening the new product predicates.

## `2026-11-13` NTP Separates Response Visibility From Time Candidates

Three fresh physical-Linux chrony campaigns passed in both synthetic local-reference
and genuinely unsynchronised server states. The six isolated targets produced 30
selected requests, 24 responses and six expected short-datagram timeouts followed
by successful same-socket recovery. NTPv3/v4, repeated origin values on separate
sockets, six excluded neighbors, 18 package replays and three post-cleanup HTTP
captures passed with no reported capture loss.

The old exact first-byte rules confused version with operation intent, missed v3
server replies and hid unsynchronised replies. The three NTP packages now require
the complete 48-byte base header: generic replies remain observable even with
LI=3 or stratum=0, while the sync package only accepts bounded time candidates
with suitable status and nonzero timestamp fields. Neither predicate proves
origin correlation, clock accuracy or successful clock discipline.

See the [source-bound NTP proof](fixtures/gewyvern_ntp_linux_x86_64_20261113.json).
chronyd ran with `-x`, without `SYS_TIME`, published ports, host mounts or external
time sources. A local reference makes the fixture appear synchronised, not
accurate. The independent client checks echoed origins; product rules do not.
NTS/MAC authentication, real KoD rate limiting, IPv6 and throughput remain unproven.
Default sparse collectors retain unsupported-offset diagnostics; this campaign
explicitly provides complete bounded packets. Timestamp evidence uses fixed-width
hex strings so JSON consumers cannot silently round 64-bit NTP values.

## `2026-11-13` SNMP Read Breadth Fixes Fixed-Offset PDU Matching

Three fresh physical-Linux Net-SNMP campaigns passed: 21 selected requests,
18 captured responses, three expected wrong-community timeouts and three
successful same-socket recovery reads. GET, GETNEXT, one-repetition GETBULK
and noSuchObject were checked independently by a native Rust client against
actual cgroup ingress/egress bytes. Shared request IDs did not merge socket
identities; three same-target neighbors were excluded. No capture loss was
reported. Nine package replays and three post-cleanup HTTP captures passed;
the shared UDP collector also passed the existing real DNS campaign.

The old rules assumed the PDU was at byte 13. With the fixture's longer
community, that byte is community content: all three old read packages missed
their packet phases on the same real capture. The new bounded BER predicate
handles variable community and definite length widths, rejecting incomplete,
sparse, malformed and oversized samples instead of guessing. Legacy sparse
test fixtures were replaced with complete BER messages.

See the [source-bound SNMP proof](fixtures/gewyvern_snmp_linux_x86_64_20261113.json).
This is bounded v2c read evidence, not SNMPv3, SET/notifications, full MIB walks,
request correlation, general UDP performance or multi-host certification.
A generic Response PDU can contain errors or exception values and is not
operation-success proof. Default sparse collectors retain unsupported-offset
diagnostics; the real campaign explicitly supplies complete bounded samples.

This note records the highest-signal findings inherited by the active `2.9.x` line
while preserving a shorter historical tail from the earlier `0.15.x`
field-validation phase.

It is intentionally short.

It is not a replacement for:

- [docs/field-validation.md](docs/field-validation.md)
- [docs/history/v1.0.0.md](docs/history/v1.0.0.md)
- [docs/history/v0.20.x.md](docs/history/v0.20.x.md)
- [docs/history/v0.19.x.md](docs/history/v0.19.x.md)
- [docs/history/v0.18.x.md](docs/history/v0.18.x.md)

Instead, it answers a narrower question for the stable line:

- what has already been observed in real validation work
- what currently looks stable
- what still looks conservative rather than strongly diagnostic

## Role In The Shelf

Treat this page as the short evidence ledger.

Use it when the question is:

- what has already been demonstrated recently?
- which release-line claims are backed by concrete observed runs?
- where did we already discover drift or conservative gaps?

Do not use this page as:

- the validation program definition
- the shortest release gate
- the main statement of what the stable line should mean

For those, use:

- [docs/field-validation.md](docs/field-validation.md)
- [docs/release-checklist.md](docs/release-checklist.md)
- [docs/history/v1.0.0.md](docs/history/v1.0.0.md)
- [docs/history/v0.20.x.md](docs/history/v0.20.x.md)

## `2026-11-13` RTSP Control Requires Real Header Semantics

Three fresh physical-Linux `--rtsp-breadth` campaigns passed against
digest-pinned MediaMTX 1.21.3. Six selected connections retained 39 packet
events, 30 TCP state events and 4,434 server-response bytes with zero reported
loss. All 33 selected commands, 12 package replays, three excluded same-target
neighbors and three post-cleanup HTTP captures passed. A separate POP3 control
passed. See the [source-bound RTSP proof](fixtures/gewyvern_rtsp_linux_x86_64_20261113.json).

The old four RTSP packages missed every terminal response: their header-name
fragments assumed a fixed byte offset, but real CSeq/Content-Base fields change
that layout. Merely broadening to `200` or `Session` would be unsafe: the real
461 SETUP refusal also carries Session, while keepalive and PAUSE return 200.
The new bounded packet-local predicate parses a complete header within 512
bytes, independently of field order/case, then requires Public, SDP content
metadata, Session+Transport, or Session+RTP-Info for the respective candidate.
Duplicate/malformed/truncated headers, wrong direction/port, body-only decoys
and ambiguous successes are rejected. Export/replay preserves the new predicate
and rejects invalid ports, unknown kinds and unsupported extra fields.

An uncaptured native Rust publisher provides private SDP before capture. The
client verifies OPTIONS, missing-path DESCRIBE (404 then EOF), fresh-connection
SDP lookup, UDP SETUP refusal followed by TCP SETUP, PLAY, GET_PARAMETER, PAUSE,
resumed PLAY and TEARDOWN. Client CSeq/session checks do not become product
dialogue-correlation claims. Every emitted receive stage is independently
checked against its actual source packet, and every server byte is reconciled.
The initial fixture's assumption that MediaMTX keeps a 404 connection open was
corrected; that development run and the old-rule failure are excluded from totals.

Existing 15 containers, six networks and 54 volumes were preserved. One pinned
MediaMTX image was pulled only on Linux; no Mac build/image work or global prune
was used. Broader API testing also found and fixed a stale SMTP signal assertion.
Core/protocol regressions passed 1,572 tests, API semantics 23, and evidence/status
closure 348, for 1,943 passes with one existing ignored test. Strict clippy and
formatting passed. The temporary build container was removed; the small local
archive excludes build objects and Docker configuration. These checks do not
count as additional media capability.

This is RTSP/1.0 plaintext control evidence, not RTSP/2.0, authentication/TLS,
UDP media, RTP delivery quality, throughput or general TCP reconstruction.
Default sparse collectors still report unsupported offsets. A signature-shaped
body beginning at a packet boundary needs context this predicate does not have.
The catalog now has real exchanges for 43 packages, not full-catalog validation;
no maturity or product version is promoted.

## `2026-11-13` POP3 Mailbox Retrieval And Recovery

Three final physical-Linux `--pop3-breadth` campaigns passed against fresh
digest-pinned Mailpit 1.33.0 targets. Six selected connections retained 111
packet events, 30 TCP state events and 3,789 complete server-response bytes,
with zero reported loss. Sixty selected commands, nine package replays,
three excluded same-target neighbors and three fresh HTTP captures passed.
A separate SMTP control passed. See the
[source-bound POP3 proof](fixtures/gewyvern_pop3_linux_x86_64_20261113.json).

Real responses exposed three missed package outcomes: signed-in success,
invalid-password denial and counted LIST readiness. Old fixtures had sparse,
misaligned text bytes and did not represent the real server. Package rules,
standalone DSL, API semantics and regression fixtures now agree on conservative
English signatures. Bare `+OK` is deliberately unclassified: USER, NOOP and RSET
share it. Unauthorized STAT and missing/deleted-message errors are not password
denial. LIST counts accept one to three decimal digits, not a hard-coded two.

The larger multiline exchange also exposed a validation-tool limit: bpftool's
raw plus decoded event JSON exceeded the generic 256-KiB stdout cap at only 37
events. The fixed 128-slot breadth map now has a dedicated 2-MiB export budget;
ordinary tool limits, stderr limits, deadlines and loss rejection remain intact.
An intermediate LIST fix incorrectly used flow-wide `all` conditions; the actual
packet cross-check caught STAT being used as LIST provenance. Final alternatives
each contain all byte checks in one packet predicate. A multi-packet regression
preserves the correct source fact; no global IR semantics were changed.

Native SMTP setup seeds two messages before capture. The selected POP3 dialogue
checks authentication refusal, unauthorized STAT, LIST/UIDL/RETR, dot-stuffed
lines and status-looking body text, missing messages, DELE refusal on later
RETR, and RSET restoring both counts and list. Complete raw server streams match
the independently received bytes; the setup is not captured request evidence.

The pinned server has a separate length discrepancy: RETR advertises stored raw
length, then its sendData helper adds another CRLF. Every retrieved message is
two bytes longer after unstuffing. This is explicitly reported with
`size_conformant:false` and exact declared/actual lengths, not hidden by trimming
capture data. LIST/STAT agree with the declared lengths; bodies equal the seeded
content plus that exact extra CRLF. Unexpected sizes or content still fail.
The [upstream RETR code](https://github.com/axllent/mailpit/blob/v1.33.0/internal/pop3/server.go)
and [sendData helper](https://github.com/axllent/mailpit/blob/v1.33.0/internal/pop3/functions.go)
explain the observed target behavior. Passing this fixture does not certify
Mailpit's POP3 conformance.

Failed development runs `dev-1`, `dev-2`, `dev-3` and `run-1` are excluded from
the final `final-1`/`final-2`/`final-3` totals. Existing 15 containers, six networks
and 54 volumes were preserved; owned targets/networks were removed, with no
global pruning or Mac image/build work. This is bounded plaintext mailbox
evidence, not TLS/APOP/SASL, arbitrary stream/dialogue decoding, alternative
server coverage, external delivery, deletion-commit durability or throughput.
An exact signature-shaped body at a packet boundary still needs context that
these packet-local product rules do not supply. Maturity remains unchanged.
Final Linux regression, API and evidence/status suites passed 1,906 tests with
one existing ignored test. Strict clippy and formatting checks passed. The
temporary build container was removed; the local evidence archive is about 7.1 MiB.

## `2026-11-13` SMTP Separates Command Replies From Message Outcomes

Three final physical-Linux `--smtp-breadth` campaigns passed against fresh
digest-pinned Mailpit 1.33.0 targets. Six selected connections retained 69 packet
events, 30 TCP state events and 3,078 complete server-response bytes with zero
reported loss. Three same-target neighbors were excluded; 24 package replays
and three fresh HTTP captures passed. See the
[source-bound SMTP proof](fixtures/gewyvern_smtp_linux_x86_64_20261113.json).
The failed `dev-1` capture is retained separately, not included in final totals.

Real responses exposed two production false positives: an unauthenticated
connection's NOOP `250 2.0.0 Ok` became message-queue success, and recipient
rejection `550 5.1.0` became post-body message rejection. Regression checks also
exposed generic `250` being used as EHLO success and recipient `2.1.5` being
used as sender acceptance. The reverse message/recipient-denial ambiguity is
now guarded too. Package and standalone rules were updated together, and every
emitted receive stage is checked against its actual packet rather than only
checking the package's terminal cookie set.

EHLO candidates now require `250-`, sender acceptance requires `250 2.1.0 `,
and queue candidates require the explicit English `250 2.0.0 Ok: queued as `
prefix. Recipient candidates use address failures `550 5.1.0 `/`550 5.1.1 `;
message-rejection candidates use `550 5.7.1 Message rejected`. These signatures
are intentionally conservative, not general command/reply correlation or proof
of transaction completion. Single-line EHLO, alternative/localized text and
split prefixes may remain unmatched. Real post-body denial was not triggered;
that package's real coverage is negative-only, with synthetic positive regression.

Across final runs the selected clients made 57 commands/body submissions,
including six accepted messages after command-order and recipient errors.
The native client checks multiline EHLO, invalid credentials, unauthenticated
MAIL refusal, NOOP, DATA-before-envelope, recipient rejection, two transactions
separated by RSET, a null sender, dot-stuffed body input and QUIT. Server reply
bytes are independently reconciled with captured bytes. Message bodies remain
uncaptured client input; acceptance does not prove mailbox delivery or persistence.

Targets used internal networks, disposable plaintext credentials, bounded tmpfs,
no published ports, no host data mounts and no external forwarding. Existing
container/network/54-volume inventories stayed unchanged after owned cleanup.
A separate MQTT/NATS control passed. No images were pulled or built on Mac.
TLS, external delivery, IMAP/POP3, other SMTP implementations, arbitrary stream
decoding, throughput and independent-host/kernel qualification remain open gates.

## `2026-11-13` MQTT/NATS Extend Real Broker Coverage

Three final physical-Linux `--messaging-breadth` campaigns passed against fresh
digest-pinned Mosquitto and NATS targets. Twelve selected connections retained
66 packet events, 60 TCP state events and 4,770 complete server-response bytes,
with zero reported capture loss. Six same-target neighbors were excluded;
27 package replays and three new HTTP captures passed. See the
[source-bound messaging proof](fixtures/gewyvern_messaging_linux_x86_64_20261113.json).
Final runs are `run-4` through `run-6`; four failed development attempts and three
successful preliminary captures are excluded from these totals.

Real Mosquitto exposed two production rule bugs. The MQTT connection success
predicate accepted only a new session, missing the valid resumed-session
`20 02 01 00` response. PUBACK was incorrectly pinned to packet identifier zero,
missing the real acknowledgement for ID 7. Package and standalone rules now
accept resumed sessions and variable observed PUBACK ID bytes. Fresh/resumed
success, refusals, reserved flags, truncated headers and different IDs have
regression coverage. The fixed native client separately checks exact nonzero
IDs; the production prefix candidate is not an ID-correlation engine.

MQTT checks empty-ID refusal, an uncaptured persistent-session seed, reconnect,
QoS 1/2 acknowledgements, binary delivery through the resumed subscription,
SUBACK and PINGRESP. NATS checks bad credentials, successful subscribe/delivery,
empty/binary/control-looking bodies, denied publication and later delivery on
the same connection. Across final runs, selected clients issued 27 MQTT and
48 NATS commands; no request payloads were captured. In-memory session resume
and acknowledgements do not prove broker crash durability or downstream storage.

The native NATS oracle also needed to accept asynchronous protocol-1 INFO updates.
These remain bounded and present in both raw bytes and decoded transcripts,
without replacing a command reply. Negative message bodies now precede the real
permission error so stage deduplication cannot hide an earlier false positive;
a final message verifies recovery. Earlier successful captures were rerun after
this stronger ordering, rather than silently reused as final-source proof.

Owned targets and networks were removed, and the existing container/network/
54-volume inventories were unchanged. A separate MySQL/Memcached control passed.
Images were prepared only on Linux, using a separate anonymous Docker config
after an expired existing login token was rejected; original credentials were
not changed. This is bounded plaintext broker coverage, not MQTT 5, TLS,
JetStream/cluster, arbitrary stream decoding, throughput or cross-host acceptance.

## `2026-11-13` MySQL/Memcached Fix Real Response Misclassification

Three final physical-Linux `--mysql-memcached` campaigns passed on kernel
`7.0.0-42-generic`, using digest-pinned MySQL 8 and Memcached 1.6 targets.
Twelve selected connections retained 81 packet events, 60 TCP state events and
3,105 complete response bytes with zero reported capture loss. Six same-target
neighbors were excluded; 21 package replays and three fresh HTTP captures passed.
See the [source-bound MySQL/Memcached proof](fixtures/gewyvern_mysql_memcached_linux_x86_64_20261113.json).
Four development attempts are excluded, including two Memcached startup/config
failures. The startup failures remain failures, not protocol acceptance evidence.

The real targets exposed four production rule gaps:

- MySQL query error `1064/42000` also became an authentication-denied candidate.
  Denial now requires `1045/#28000`; the query-error path requires a complete
  protocol-4.1 ERR prefix at command response sequence 1.
- Memcached GET miss status `0x0001` also became a value candidate. Success now
  requires status zero, four flags-extra bytes and an observed 24-byte header.
- Memcached oversized SET rejection `0x0003` became a stored candidate. Success
  now requires status zero and the observed header end.
- Actual APPEND-to-missing-key `NOT_STORED` (`0x0005`) was missed by a SET-only
  rule. SET/APPEND/PREPEND alternatives now share the same status-checked phase;
  APPEND is real-target evidence, while PREPEND also has synthetic regression.

Package and standalone DSL rules were updated together. The validator checks
each matched packet's actual status, rather than letting a later success on the
same socket hide an earlier false positive. MySQL exercises wrong credentials,
five queries including a syntax error, NULL/empty rows, recovery and PING.
Memcached exercises missing keys, rejected writes, unknown commands, successful
reads after errors and empty/binary values. Selected clients issued 15 MySQL
query messages and 39 Memcached commands across the final campaigns.

These fixtures use isolated disposable credentials, internal networks and no
published ports or host data mounts. Images were prepared only on Linux; the
runner itself never pulls images. Full framed client responses are independent
oracles, not invented kernel facts. Seven-byte reads do not force TCP segments.
All owned targets/networks were removed and the existing container/network/
54-volume inventories stayed unchanged. A separate PostgreSQL/Redis control
campaign also passed; its counts are not included in the totals above.
This does not prove TLS, arbitrary TCP reassembly, process attribution, request
payload capture, MySQL caching-SHA2/auth switching/prepared statements,
Memcached text/meta/SASL/UDP, throughput or cross-host/kernel breadth.

## `2026-11-13` Database Boundaries Preserve Transaction State And Byte Values

Three additional physical-Linux `--data-breadth` runs passed against fresh real
PostgreSQL/Redis targets. Twelve selected connections retained 120 packet events,
60 TCP state events and 4,515 complete server-response bytes with zero reported
loss. Six unselected neighbors stayed excluded; eighteen package replays and
three fresh HTTP captures passed. See the [transaction/value boundary proof](fixtures/gewyvern_data_boundaries_linux_x86_64_20261113.json).
The previous schema-1 campaign remains bound to its original source revision and
is retained unchanged; these new totals are separate, not cumulative.
Final-source campaigns are `run-4` through `run-6`; three successful pre-final
development runs are excluded after a test-only static-check spelling fix.

PostgreSQL now exercises ten simple-query messages per selected authenticated
connection, including `BEGIN` and `ROLLBACK`. The failed transaction remains in
ReadyForQuery `E`; the next query returns `25P02` rather than a row. Only rollback
returns to `I`, after which row `45` arrives. SQL NULL and empty text remain
distinct. Redis adds empty bulk values, an eight-byte value containing NUL,
non-UTF-8 data, CRLF and `-ERR`, and three pipelined GET replies. Across the three
runs, selected clients issued 30 PostgreSQL simple-query messages and 63 Redis
commands, including nine pipelined commands. No request payload was captured.

The bounded validation parser previously supported only non-null text rows,
idle readiness and UTF-8 bulk values. Schema 2 now records transaction states
and command tags, emits JSON null for SQL NULL and preserves non-UTF-8 Redis
bytes as hex without lossy replacement. This extends the test oracle, not the
production runtime into a general database driver. Seven-byte client reads
exercise partial I/O; they do not force TCP packet segmentation. Synthetic
fragmented-write/malformed-frame unit controls remain separate from kernel facts.

A new synthetic negative regression also exposed a production rule gap: the
SQLSTATE end-byte predicate checked presence but accepted a nonzero byte. Both
PostgreSQL error package and standalone rules now require the zero terminator.
The before-fix failure is archived; valid real server responses still match.
Canonical English field-layout limitations remain explicit.

All six owned targets and networks were removed; existing container/network/
54-volume inventories were unchanged. No image pulls, host data mounts or public
ports were used. The existing streaming ABI is unchanged. This does not close
TLS/SCRAM, extended queries, general TCP reassembly, RESP3/arrays/cluster,
throughput or independent-host/kernel gates.

## `2026-11-13` PostgreSQL/Redis Expose And Fix An Error Classification Bug

Three physical-Linux `linux-tcp-capture --data-breadth` runs used fresh internal
PostgreSQL 16 and Redis 8 targets on kernel `7.0.0-42-generic`. Twelve selected
connections retained 78 packet events and 60 TCP state events with zero reported
loss. Six same-target unselected neighbors were excluded. Complete server streams
totaled 2,985 bytes and matched native client I/O byte-for-byte from observed
SYN-ACK origins. See the [source-bound database/cache proof](fixtures/gewyvern_data_breadth_linux_x86_64_20261113.json).
Three development runs are excluded from these final totals.

The real PostgreSQL target exposed a production false positive: the old
authentication-denial predicate matched any `E` message, including a successful
login's later division-by-zero query error. Framed responses distinguish SQLSTATE
`28P01` from `22012`. The authentication and query-error package/standalone rules
now require different conservative English severity/SQLSTATE prefixes; crossed
errors, a lone `E` and missing sampled end bytes have regression coverage.
This is not a general decoder: reordered/localized fields, split prefixes and
fatal query failures can remain unmatched.

PostgreSQL returned rows `42` and `43` around the failed query on the same
connection. Redis exercised NOAUTH, WRONGPASS, authenticated SET/GET, missing-key
nil, WRONGTYPE, unknown-command ERR, successful GET after errors, and a normal
bulk value whose text begins `-ERR`. Across the final runs the selected clients
issued nine PostgreSQL queries and 42 Redis commands; request payloads were not
captured. Authentication-message, ReadyForQuery and bulk-response candidates
must not be promoted to login success, query success or key existence.

Six existing packages produced eighteen identical JSON replays. The bounded
parser is shared between independent client and kernel byte sources, not an
independent-parser oracle. Raw packet facts are not resegmented at message
boundaries; missing process/route probes stay explicitly unavailable. The new
finite 1,024-byte prefix uses a per-CPU scratch map, retaining the existing
64-byte streaming prefix and 128-byte event ABI. Streams exceeding 4 KiB,
truncated prefixes, gaps, conflicting overlaps and reported loss fail closed.

All six owned targets and networks were removed. Container/network/54-volume
inventories were unchanged, with no published ports or host data mounts. Redis
was preloaded on Linux during preparation; the runner never pulls images. Data
uses bounded tmpfs and disposable fixture credentials. Fresh 64-byte HTTP
capture passed after every campaign. Builds and images stayed off the Mac.

This closes bounded plaintext database/cache correctness and same-connection
recovery, not throughput, generalized TCP reassembly, TLS/SCRAM, extended queries,
RESP3/cluster/persistence, SQL-injection detection, arbitrary process attribution
or independent-host/kernel acceptance.

## `2026-11-13` UDP/DNS Adds Real Bidirectional Datagram Evidence

Three physical-Linux `linux-udp-capture` runs on kernel `7.0.0-42-generic`
used fresh internal CoreDNS targets and six selected UDP sockets. Across 27
queries, all 27 request and 30 response datagrams were captured with zero
reported loss. Three same-target unselected neighbors were excluded. Each run
covered A-answer success, FORMERR/SERVFAIL/NXDOMAIN/REFUSED, a TC reply and a
bounded dropped-response timeout followed by success on the same socket.
See the [source-bound UDP/DNS proof](fixtures/gewyvern_udp_dns_linux_x86_64_20261113.json).

The real target exposed an incorrect one-response-per-query assumption in the
new fixture: its FORMERR and REFUSED templates each emitted two datagrams.
The client now retains up to four responses in a fixed 50-ms observation window;
every response must match the captured bytes and question. No datagram is
silently dropped or replaced from client data. This behavior follows the target's
[template response path](https://github.com/coredns/coredns/blob/v1.15.0/plugin/template/template.go)
and [error-return convention](https://github.com/coredns/coredns/blob/v1.15.0/plugin/plugin.go).
The recorded elapsed time includes that observation window and is not RTT.
Three development runs are excluded from the final totals.

Three production gaps were fixed: short UDP payloads could match DNS error
codes without an observed header end, only NXDOMAIN opened DNS-error IR, and
alternative RCODEs could be treated as missing sequential stages. The package
and standalone DSL example now declare/check offsets 2, 3 and 11; each RCODE
independently produces IR without missing-alternative findings. Regression
tests cover payload lengths 0-11, missing sampled bytes, QR=0, NOERROR, wrong
port/direction/transport, and unrelated operations/modules. These predicates
remain packet-local candidates, not a general DNS decoder.

The same captured facts produced six DNS package projections with deterministic
JSON replay. Only packet metadata was supplied: no TCP transitions, process
identity or route facts were invented. Two sockets sharing one DNS ID stayed
separate; nine queries per run are not nine runtime flows. TC and timeout were
not promoted to successful resolution or an invented RCODE. All owned resources
were removed, the container/network/54-volume inventories were unchanged, and
fresh HTTP capture passed after each run. The official image was preloaded only
on Linux; the runner never pulls images or changes the host resolver.

This closes a bounded IPv4 DNS correctness slice, not general UDP load, recursive
resolution/cache behavior, IPv6/fragment reassembly, EDNS/DNSSEC/DoH/DoT, TCP
fallback, arbitrary process attribution or independent-host/kernel acceptance.

## `2026-11-13` Real FTP/LDAP Responses Close A Protocol Breadth Gap

Three independent physical-Linux `--auth-breadth` campaigns used fresh private
vsftpd and OpenLDAP containers and unmodified protocol packages. Across twelve
selected connections, FTP 530/230 and LDAP 49/0 responses matched independently
parsed client responses byte-for-byte. Six additional denied connections to the
same targets were excluded by owned socket identity. All 42 packet events and
60 TCP state events were retained without reported loss. See the
[source-bound breadth proof](fixtures/gewyvern_auth_breadth_linux_x86_64_20261113.json).
The recorded final-build campaigns are `run-4` through `run-6`; three earlier
development campaigns are excluded from these totals. Partial response reads
and writes share an absolute exchange deadline instead of restarting a timeout
for each fragment.

The same facts exercised `ftp/denied`, `ftp/session`, `ldap/bind-denied` and
`ldap/bind`: twelve package projections preserved facts, flows, reasons, stages
and IR through JSON replay. Each matching stage referenced a captured packet.
The generic LDAP bind-response phase is not an authentication-success label;
the framed BER result code supplies that distinction. Process and route probes
declared by the packages but not collected here are now explicitly marked
unavailable in the generalized capture adapter. No process identity, route or
request-side payload fact was fabricated.

The old container cleanup could leave anonymous image-declared volumes behind.
Owned-container cleanup now includes anonymous volumes and this campaign checks
their absence. All six target containers, six internal networks and six FTP
volumes were removed. Existing container identities and the 54-volume inventory
were unchanged. No images were pulled or ports published, and fresh HTTP
capture/replay passed after each campaign.

This is evidence of bounded plaintext authentication diagnosis across text and
binary protocols, not arbitrary protocol recognition or exploit detection.
Responses must fit the complete captured ranges; truncated packet prefixes,
gaps, conflicts, malformed frames and unsupported extensions are rejected.
Beyond the later bounded UDP/DNS and PostgreSQL/Redis slices above, IPv6,
encrypted-transport observability, additional database/cache protocols, FTP data
channels and LDAP search/modify/SASL remain separate breadth gates.

## `2026-11-13` Hour-Scale Soak Separates Live Objects From Observer And Cache Retention

Three twenty-minute physical-Linux capture/runtime windows in one process
delivered and analyzed **287,594,379** measured events with zero ring loss. Each
window ended with full teardown and thirty seconds idle; fresh HTTP capture and
reanalysis passed afterward. The two-core/512-MiB fixture, 1-MiB ring, two clients
and independent 256-fact batches were unchanged. No builds or tests ran during
load. See the [source-bound hour proof](fixtures/gewyvern_capture_memory_hour_linux_x86_64_20261113.json).

The earlier diagnostic retained sample trees and compact reports in memory.
That observer bias is now removed: complete samples stream to private JSONL
files through two fixed 8-KiB buffers; cycle reports are dropped before clean
checkpoints. The final result tree is assembled afterward. A validator-only,
opt-in forwarding System allocator counts live requested Rust bytes and blocks
across threads without allocation inside its callbacks. Services retain their
normal allocator, even when the feature is enabled. Audited throughput has
additional counter overhead and is not an ordinary-build performance comparison.

All three clean checkpoints returned to **6,529 live Rust bytes / 80 blocks**,
one thread and four observed descriptors. Load RSS peaks were 26,604 / 43,088 /
43,600 KiB; clean RSS was 24,428 / 24,716 / 27,416 KiB. The final diagnostic-only
trim reclaimed 16,944 KiB, reducing RSS to 10,472 KiB without changing live Rust
counts. No forced trim occurred during load. This establishes reusable free-page
retention rather than equating resident pages with live application objects.

The remaining default-cache nonfree estimates were 130,476 / 156,176 / 171,409
bytes. Two separate no-traffic controls each performed 256 main-thread and 256
worker-thread snapshots, retaining no history until measurement ended. Rust live
counts stayed exactly flat within each series. With normal caching, observer
nonfree estimates grew; worker exit released 26,428 bytes of that estimate.
With `glibc.malloc.tcache_count=0` applied only to the diagnostic process, all
256 main-thread estimates were exactly 7,646 bytes and all 256 worker estimates
exactly 10,526 bytes. Output-argument lengths explain the different absolute
Rust baselines between processes; comparisons use each series' own baseline.

A separate cache-disabled **three-by-five-minute real capture** control then
delivered another 73,906,197 events without loss. Its clean Rust counters were
6,540 bytes / 80 blocks throughout; nonfree estimates warmed from 35,468 to
38,283 bytes and stayed exactly 38,283 in the third cycle. Recovery passed again.
This supports cache fill, allocator bookkeeping and reclaimable pages as the
observed growth mechanisms. It does not provide exact attribution of every C
allocation, indefinite leak freedom, continuous cross-batch session coverage,
or independent-host/kernel breadth. No production cache setting or automatic
trimming policy was introduced. The historical schema-1 proof below is preserved
as originally measured, not relabeled as report-free evidence.

## `2026-11-13` Fifteen-Minute Same-Process Soak Identifies Allocator Retention

Three consecutive 300-second capture/runtime windows, each followed by teardown
and thirty seconds idle, delivered and analyzed 72,427,397 measured kernel events
without ring loss. They ran on one physical Linux 7.0.0-42/glibc 2.43 host with the
existing two-core/512-MiB fixture limits and independent 256-fact batches. No
builds or tests ran concurrently. Delivery was 82,326 / 76,930 / 82,150 events/s;
analysis-completion p99 was 22.608 / 22.684 / 22.693 ms. This is a retention
diagnostic, not a new no-capture throughput comparison. See the
[source-bound memory soak proof](fixtures/gewyvern_capture_memory_soak_linux_x86_64_20261113.json).

Sampled load RSS peaks were 26,840 / 39,664 / 37,332 KiB. After teardown and idle,
RSS was 20,764 / 17,872 / 22,944 KiB; every cycle returned to one thread and four
observed descriptors. All eight allocator arenas remained reusable. The final
snapshot classified 22,558,560 bytes as free arena space versus approximately
194,736 nonfree bytes. A single diagnostic-only trim reduced RSS from 22,944 to
10,576 KiB, releasing 12,368 KiB. Fresh HTTP capture/replay then passed. No trim
occurred during load, and no production allocator setting was changed.

This supports allocator retention as the dominant observed RSS increase, not a
demonstrated batch-object leak. The allocator's nonfree estimate includes metadata,
caches and compact diagnostic reports; its small per-cycle increase is not fully
attributed or certified leak-free. A separate warmed, thread-local Rust allocation
regression covers normal completion, abandoned partial batches and rejected input:
all 131,186,836 requested bytes and 799,705 allocations were released. That test
does not account for C allocations, RSS, other execution paths or indefinite runs.

The new `--capture-soak` entrypoint also keeps missing/duplicate allocator totals
fail-closed. Real-host preflight exposed glibc 2.43's omission of the old fastbin
totals; the parser now handles both schemas explicitly and rejects a per-arena
fastbin whose global total is missing. Private exclusive snapshot files reject
existing files and symlinks. Longer sessions, slow residual growth, paused-consumer
retention and additional physical hosts/kernels remain separate follow-ups.

## `2026-11-13` Load Recovery Passes And Installed Helper Boundaries Are Hardened

The owned-loopback runtime campaign ran on the physical Linux 7.0.0-42 host,
with two clients, a two-core quota, 512 MiB limit, 1-MiB ring and independent
256-fact analysis batches. Both sixty-second normal windows were complete:
4,525,422 and 4,676,915 measured events, with zero ring output failures.
Mean analyzed delivery was 76,665 events/s against the same campaign's 91,478
requests/s no-capture baseline (ratio 0.8381). CPU was approximately the full
two-core quota for the entire fixture, not just the collector. Analysis p99
upper bounds were 23.411/23.200 ms. See the
[source-bound reliability proof](fixtures/gewyvern_ebpf_reliability_linux_x86_64_20261113.json).

Pausing consumption for about two seconds lost 176,969 of 793,060 events;
the remaining 616,091 were delivered and analyzed. Accounting reconciled and
the phase remained explicitly incomplete. Its p99 exceeded the 100-ms histogram
range and stayed null, not zero; the exact maximum was about two seconds.
The following normal window and fresh HTTP capture/replay passed. Separate
real-kernel map loss, event-budget overflow, snapshot-gap, error, abort and
SIGKILL cases all rejected incomplete evidence and recovered with fresh capture.

No new capture correctness failure was observed in this bounded campaign.
Later-window process RSS still increased by 1,288 KiB and peaked at 60,348 KiB
(58.93 MiB); after capture, baseline RSS was 47,488 KiB. No OOM or memory-limit
event occurred. This does not establish long-duration leak freedom, and retained
RSS must not be equated with live collector allocations or cgroup charges.

The preflight did expose an installed-policy failure: the generated nonterminal
wildcard was rejected by the host's default sudo-rs. The template and native
provisioner now use terminal wildcards, with exact command arity/order and
bounded identifiers still enforced by the helper. Both policy parsers accepted
the template; the native provisioner prevalidated the installed policy. The
original UID 1001 stayed authorized; missing device arguments and arbitrary
passwordless commands remained rejected. No unrestricted sudo rule was added.

The fixed helper was also still version 2.0.0 and its source path design relied
on the build checkout. Five allowlisted BPF/loader sources now ship inside the
binary and are exclusively materialized in a private directory. This removes
runtime dependency on mutable or removed workspace C files. The installed helper
was updated to the then-current Cargo package version 2.5.0 (the source commit is
labelled 2.6.1; this is not a release artifact). Dedicated-account tracepoint,
kprobe and TC tests passed through default sudo on an owned dummy interface.
The old binary/policy backups remain on Linux only. This is one physical host
and one kernel, not a replacement for the wider compatibility matrix.

## `2026-11-11` Mixed Packetization Validates Byte Ranges Beyond Fixed Echoes

The native `linux-tcp-capture --capture-mixed` campaign extends the owned-loopback
checks beyond the fixed 64-byte echo shape. Two physical Linux runs each completed
four fresh-socket epochs: variable logical sizes (1/7/8/63/64/65/511/4096 bytes),
split writes, four-message coalesced exchanges, and a repeated variable case.
Every epoch includes a same-cgroup, same-listener unselected neighbor, plus
client write-half-close before the final response is read and verified.
See the [source-bound mixed-capture proof](fixtures/gewyvern_capture_mixed_linux_x86_64_20261111.json).

For the two selected clients, each epoch has 2,048 logical messages and
1,232,640 response bytes. Both runs observed these different event counts:

| Write Pattern | Logical Messages | Captured Events |
| --- | ---: | ---: |
| Variable-size writes | 2,048 | 2,048 |
| Split writes | 2,048 | 6,144 |
| Four-message coalesced exchanges | 2,048 | 512 |

The acceptance oracle uses per-cookie TCP sequence and payload byte ranges,
not message/event equality. Across both runs, 21,504 actual kernel events were
analyzed in 84 bounded runtime batches, with eight same-adapter JSON reanalyses.
Kernel output failures and malformed events were zero. The selected response
ranges total 9,861,120 bytes; only 645,120 prefix bytes were actually captured
and checked. Full-byte application integrity is independently verified and must
not be presented as full-payload capture. The eight unselected neighbors echoed
another 4,930,560 bytes without entering the capture. All 24 socket identities
were distinct across both campaigns.

Wrong prefixes, foreign identities, framing errors, gaps and overlaps are
rejected rather than silently repaired. TCP sequence wraparound and rejection
atomicity have unit coverage; the live runs did not deliberately force a wrap
or introduce retransmissions. Fresh post-campaign HTTP boundary capture/replay
passed twice. No new correctness failure was observed within this scope.

The sampled process RSS high-water was 26.42 MiB and the largest observed
kernel-to-batch-analysis completion latency was 33.20 ms. These short fixtures
include setup/replay and batch-fill effects: they do not establish sustained
throughput, resolve the previous long-run RSS question, or prove generic TCP
reassembly, vulnerability detection, cross-batch sessions or multi-host support.
Linux regression passed 1,331 functional/contract tests, including explicit
Unix/TCP inputs. Strict Clippy and formatting passed. Owned BPF links, pins and
cgroups were cleaned, temporary containers removed, and the administrative
session closed. Other running services were left unchanged; macOS received
reports only and performed no compilation or container-image pull.

## `2026-11-11` Separate Release CPU From Quota Wait Before Reusing Payload Buffers

The capture adapter now pairs stage wall time with consumer-thread CPU time.
In the two instrumented pre-optimization normal windows, release accumulated
7.79/7.39 s of wall time but 5.02/5.19 s of CPU time, including warmup.
The remainder is a non-CPU residual, not a direct quota-wait measurement.
Fixed-input runs under a quarter-core quota took 0.412-0.587 s of wall time
but 0.110-0.137 s of CPU; cgroup throttling increased by 0.301-0.447 s.
The same input under a two-core quota recorded no new throttling. Clock overhead
is explicit, and short conversion/ingest CPU samples are not extrapolated.
See the [source-bound CPU/allocation proof](fixtures/gewyvern_runtime_allocation_profile_linux_x86_64_20261111.json).

Allocation accounting identified repeated payload-index construction/destruction.
The private capture adapter now reuses at most 256 maps with at most 64 payload
entries each, without changing public facts or export formats. Values are fully
overwritten; length/offset mismatches rebuild the map. Invalid inputs cannot
consume a cached buffer. Recycling happens only after batch checks and sampled
reanalysis; cached values are freed when the sink is dropped.

For three 32,768-record fixed-input runs per version, conversion allocations
fell from 294,912 to 34,816 (88.19%), and batch-release deallocations from
303,488 to 74,112 (75.58%). Median release CPU fell from 30.763 to 1.077 ms;
whole timed-region CPU fell from 106.420 to 75.652 ms (28.91%). These are
test-only System call counts, not memory-residency measurements. Setup and
teardown are outside that timed region. Separate final sink teardown measured
0.367-0.387 ms of CPU and 6,360 deallocations, releasing 1,085,939 requested
bytes, including its catalog and histogram as well as retained payload maps.

The first optimized physical Linux campaign retained the same two clients,
two-core quota, 1-MiB ring and 256-fact batches. Its two normal windows analyzed
5,003,184 and 5,142,345 measured events with zero loss. Average release CPU per
batch fell from 297.55 to 13.36 us. Mean throughput rose from 70,758 to 84,519
events/s, but the no-capture baseline also rose from 92,970 to 103,343 requests/s.
Therefore the raw 19.45% gain is not wholly attributed to this patch: the
capture/baseline ratio changed from 0.7611 to 0.8179. This is a sequential
comparison, not a randomized causal estimate. Analysis p99 upper bounds changed
from 26.633/26.725 ms to 22.713/22.819 ms; quota-driven tails remain visible.

The later normal-window RSS peak rose from 35.52 to 44.25 MiB, despite bounded
pool occupancy. Do not call this a memory optimization or infer long-run leak
freedom from short samples. Per-phase cgroup memory charges and process RSS
have different scopes. Intentional pause still caused 200,396 output failures,
exactly matching sequence gaps; the following normal phase was complete, and
fresh post-pressure HTTP capture/replay passed. No transport, payload-integrity
or OOM/limit failure occurred. Linux functional/contract regression passed 1,328
tests; the profiling fixture passed 15 runs. Strict Clippy and formatting passed.

A final-source confirmation campaign delivered another 5,198,639/5,192,261
normal-window events without loss, averaging 86,573 events/s against its own
104,336 requests/s baseline. Release CPU remained 12.67/12.82 us per batch.
The later RSS peak was again higher, at 44.43 MiB, with 604 KiB growth within
that sixty-second window. This confirms the high-water observation, not its
cause or long-term stability. Pause loss reconciled at 198,560 events and fresh
capture/replay passed again. All three campaigns cleaned their owned BPF links,
pins and cgroups; temporary containers were removed, seven unrelated running
containers were unchanged, and the administrative session was closed. macOS
received reports only, without compiling or pulling container images.

## `2026-11-11` Explicit Catalog Reuse Removes The Runtime Batch Hotspot

Bounded stage timing identified repeated protocol-directory discovery inside
every batch export, including batches whose custom operation has no protocol IR.
`RuntimeExportContext` now lets callers retain an immutable catalog summary and
reuse it through `export_bundle_with_context`/`into_export_bundle_with_context`.
The continuous runtime adapter uses one context per phase, including sampled
reanalysis. Original export methods still rediscover; there is no global cache.
Tests cover output equality, aliases, stable old snapshots and explicit refresh.
See the [source-bound profile and live proof](fixtures/gewyvern_runtime_catalog_profile_linux_x86_64_20261111.json).

Three identical synthetic 32,768-record runs before and after the change gave
median timed-region durations of 3.404 s and 0.103 s. Median analysis time per
256-fact batch fell from 25.564 ms to 86.32 us. Setup is excluded from those
durations: the optimized context also performs one catalog discovery, with a
27.04-ms median. These are fixed-input hotspot measurements, not live packet
throughput, and stage timers measure wall time rather than CPU time.

The subsequent physical Linux five-phase campaign retained the 1-MiB ring,
256-fact batches, two clients and two-core/512-MiB/32-task limits. Its two
sixty-second normal windows delivered and analyzed 4,809,997 and 4,783,236
events, with zero output failures or sequence gaps. Mean throughput was
79,913 events/s versus a same-run no-capture baseline of 102,750 requests/s.
The preceding pre-optimization runtime campaign averaged 8,206 events/s and
lost about 88%; this sequential comparison is not a randomized experiment.

Mean kernel-to-batch-analysis latency was 1.731/1.714 ms; p99 upper bounds were
26.929/26.896 ms and maxima 31.644/31.949 ms. The tail remains visible rather
than being replaced by the mean. Both windows used approximately two cores of
whole-test CPU and showed quota throttling. RSS peaks were 25.53/29.34 MiB;
neither short samples nor a bounded active batch establish long-duration leak
freedom. No transport, byte-integrity or memory-limit/OOM failure occurred.

Pausing the consumer for 2.0002 seconds still caused 197,472 output failures,
exactly matching observed sequence gaps. That phase remains incomplete, while
the following normal window was complete again. Fresh post-pressure HTTP
capture/replay passed. Build settings still optimize the project package only,
with dev-profile dependencies. This is opt-in bounded packet-batch analysis,
not a blanket performance claim for existing callers, durable storage or
continuous cross-batch sessions; no release gate or tensor maturity is promoted.

Linux regression passed 1,322 functional/contract tests, including protocol
registry, protocol IR, failure paths and explicit Unix/TCP input. The separate
profiling fixture passed all six before/after runs; seven existing performance
benchmarks were not run. Strict Clippy and formatting passed. Owned capture
resources and temporary containers were removed; seven unrelated running service
containers were unchanged. The administrative session was closed, and macOS
received 276 KiB of reports without any build or image pull.

## `2026-11-11` Bounded Runtime Batch Analysis Exposes Sustained Overload

This is the historical pre-catalog-reuse measurement; the section above records
the subsequent optimization without replacing these original observations.

`linux-tcp-capture --capture-runtime` now sends every delivered event through
actual `RuntimeSession` ingestion, flow/program/reason analysis and bundle
construction. Independent batches are capped at 256 facts; completed results
are checked and released, rather than accumulating an ever-growing session.
Representative batches undergo JSON roundtrip and fresh-session reanalysis with
the same native capture adapter and DSL rules. This recomputes program results
instead of relying on generic offline replay's retained program output. No
synthetic TCP transitions, process attribution or packet exports are introduced.
See the [source-bound runtime batch proof](fixtures/gewyvern_capture_runtime_linux_x86_64_20261111.json).

The physical x86_64 host completed the same five-phase campaign under a two-core,
512-MiB, 32-task cgroup limit. The two sixty-second unpaused windows delivered
and analyzed 499,997 and 495,389 events: 8,242 and 8,170 events/s, including final
drain time. They rejected 3,648,228 and 3,625,081 observations, respectively,
or 87.95%/87.98% of selected response events. Both windows are explicitly
incomplete. Mean kernel-to-batch-analysis completion latency was 957/966 ms,
with maxima of 1.273/1.272 seconds. All reported percentiles overflow the
100-ms histogram range and remain null, not zero or a guessed percentile.

The deliberate two-second consumer pause produced 686,270 measured output
failures; 73,245 measured events still reached analysis after resumption.
Across all three capture phases, including warmup, 1,139,136 received facts
were ingested and analyzed in 4,455 bounded batches, with nine representative
batch reanalyses passing. Kernel totals reconcile with deliveries plus output
failures. Observed sequence gaps are a lower bound: rejected trailing events
need not have a later received sequence to reveal their gap.

This is a **performance gap, not lossless runtime acceptance**. The runtime
campaign's no-capture mean was 104,175 requests/s. A subsequent same-build
observer-only campaign still delivered 9,346,144 measured events without loss
in its two unpaused windows, averaging 77,869 events/s with p99 of 9 us. Its own
baseline was 97,665 requests/s, so cross-campaign raw rates are not a controlled
isolated-cost comparison. The large runtime-path deficit warrants profiling
conversion, ingestion and analysis separately; simply enlarging the ring would
not resolve sustained excess production.

Normal runtime-phase RSS peaks were 25.39/42.97 MiB. Within each window RSS grew
608/888 KiB; the larger inter-phase increase includes shared allocator and
reporting state and is not evidence of long-duration leak freedom. No transport,
byte-integrity or cgroup memory-limit/OOM error occurred. The build optimized the
project package at level 2 while dependencies used the dev profile, not full
release. CPU includes clients, servers, observer and runtime, not isolated
analysis cost. Both campaigns passed fresh post-pressure HTTP capture/replay.

The independent-batch adapter does not preserve cross-batch session context,
persist the full stream or establish generic-adapter offline replay. Source
and report hashes distinguish this diagnostic result from production claims;
no release gate or status-tensor maturity is promoted.

Related Linux regressions passed 739 unique tests, including explicit Unix/TCP
input cases; seven existing performance benchmarks were not run. Strict Clippy
including test targets and formatting checks passed. Measurement source hashes
and the final equivalent modulo-to-`is_multiple_of` lint adjustment are recorded
separately. Owned BPF resources and temporary build/check containers were removed;
the seven unrelated running service-container IDs were unchanged. Administrative
credentials were invalidated and the session closed. macOS received 468 KiB of
reports, with no local build or image pull.

## `2026-11-11` Continuous Ring Delivery And Consumer Backpressure

The opt-in `linux-tcp-capture --capture-stream` backend now uses the same BPF
packet parser with a fixed 1-MiB ring, 128-byte records and a Rust/libbpf reader
limited to 512 callbacks per batch. No unbounded queue is introduced. Ring
output failure rejects the new observation without blocking network traffic;
malformed selected packets have a separate counter. The previous 128-slot
snapshot mode remains an explicit control. See the [source-bound continuous-delivery proof](fixtures/gewyvern_capture_stream_linux_x86_64_20261111.json).

On the same physical x86_64 kernel `7.0.0-42-generic`, two sixty-second normal
windows delivered 5,265,737 and 5,347,700 checked response events with zero
observed output failures or echo-sequence gaps. Both complete observations
include their warmup. Normal measured delivery averaged 88,424 events/s versus
104,499 requests/s without capture: 15.38% lower throughput under the same
two-core quota, including reader, byte checking and timestamp/histogram work.
These costs cannot be replaced with the previous discard-only 1.56% comparison.
Kernel-to-Rust delivery p50/p95/p99 upper bounds were 4/5/7 us in both windows;
maximum delivery latency was 24.39/21.02 ms, with CPU quota throttling visible.

Pausing the drained consumer for 2.0002 seconds produced exactly 199,283 output
failures and the same number of observed echo-sequence gaps. The ten-second
window still delivered 716,487 events after resuming. Its observation remains
incomplete, not silently repaired. All 7,710 buffered old records exceeded the
100-ms histogram range; the maximum was about two seconds and p99 is explicitly
null/overflow, never zero. Counts reconcile as `received + dropped == total`.
The following normal window was complete again, demonstrating renewed production
and consumption, not just draining the original buffer.

Normal-stream sampled RSS peaks were 9.88/13.54 MiB; these include the shared
test process, mapping, allocator and metric storage, not isolated collector cost.
No transport/byte-integrity error or cgroup memory-limit/OOM event occurred.
Owned links, pins and cgroups were removed. Fresh split-prefix replay, the old
loss/overflow/error/abort/SIGKILL campaign, loopback and Juice Shop paths passed.

Related Linux regressions passed 735 unique tests, including explicit Unix/TCP
socket-input cases; seven existing performance benchmarks were not run. Strict
Clippy including test targets and formatting checks passed. Tested source hashes
match the local worktree. The seven unrelated running service-container IDs were
unchanged, temporary build/check containers were removed and the administrative
session was closed. macOS received only 480 KiB of reports, with no build or image pull.

This proves a bounded kernel-to-Rust delivery path and explicit slow-consumer
loss accounting on one host. The sink is an echo-integrity/latency observer,
not full `RuntimeSession` ledger ingestion or durable storage. Arbitrary-network
retransmission handling, open-loop tails, long-duration leak freedom and
supervisor/host-crash recovery remain outside this proof. No release gate or
status-tensor maturity is promoted.

## `2026-11-11` Sustained Capacity-Exhausted Capture Pressure

The physical Ubuntu x86_64 host (`7.0.0-42-generic`, Ryzen 7 7735H) completed
baseline/capture/capture/baseline phases with sixty measured seconds each and
two seconds of warmup. Two owned loopback clients exchanged checked 64-byte
requests and echoes, one request in flight per client. The native test cgroup
was capped at two CPU cores of quota, 512 MiB and 32 tasks. No build or regression
suite ran concurrently. See the [full metric definitions and compact proof](fixtures/gewyvern_capture_load_linux_x86_64_20261111.json).

Across 24,803,972 measured requests, average baseline throughput was 104,159/s
and capacity-exhausted capture throughput was 102,537/s, a 1.56% reduction in
this experiment. Baseline repeat drift was +0.044%; capture repeat drift was
-0.190%. Baseline RTT p99 upper bounds were 26/27 us, capture p99 was 27/27 us;
all p50/p95 values were 17/22 us. Worst RTT was 15.74 ms. Both modes used roughly
200% of one CPU core and were quota-throttled, so the numbers are quota-bound,
closed-loop application RTTs, not isolated BPF cost or open-loop tail bounds.

The snapshot sampler used in this comparison has 128 slots and no
continuous consumer. Both maps filled during warmup. The measured capture
windows observed and budget-rejected exactly 6,158,248 and 6,146,484 response
events, respectively. Measured rejection was 100%; including warmup it was
approximately 99.99799%. This is **evidence rejection, not network packet loss**.
Counters reconciled with completed requests, no incomplete packet export was
published, and there were no transport or byte-integrity errors. It would be
incorrect to advertise these results as lossless sustained capture throughput.

Sampled process RSS peaks were 6.57/7.32/8.93/9.81 MiB in phase order. The first
capture cgroup charged up to 47.0 MiB, versus 3.32 MiB on the second capture;
cgroup charges include setup/cache/kernel state and are not process RSS. All
phases share one process and retained reporting/allocator state, so neither
the inter-phase RSS difference nor cgroup charge is a clean collector-only
memory overhead measurement. No cgroup memory limit/OOM event occurred. These
short samples do not establish long-duration leak freedom.

Both capture links and every owned pin/cgroup were removed. A fresh real split
HTTP-prefix/body-decoy capture and deterministic replay passed after pressure.
At this snapshot-only stage, continuous drain/backpressure and capture delivery
latency were unproven; the continuous-ring campaign above now covers that bounded
path. Complete runtime ingest performance remains unproven, and status-tensor
maturity is not promoted.

Related Linux regressions passed 732 unique tests, including the explicit Unix
and TCP socket-input cases. Strict Clippy including test targets and formatting
checks passed; seven existing performance benchmarks were not run and are not
counted as passes. The seven unrelated service-container IDs were unchanged.
Temporary build/check containers were removed, the administrative session was
closed, and macOS received only 152 KiB of reports with no local build or image pull.

## `2026-11-04` Capture Loss, Limits And Worker Recovery

The native `linux-tcp-capture --capture-recovery` campaign passed repeated runs
on the physical Ubuntu x86_64 host, kernel `7.0.0-42-generic`. Exactly 128 packet
events exported and replayed successfully. Packet overflow recorded 131 events
with three dropped; TCP-state overflow recorded 160 with 32 dropped. A two-entry
map produced real update failures (five observed, three dropped), while deleting
one detached snapshot entry produced four entries for five counted events and
zero reported drops. All incomplete cases were rejected before packet export.
See the [bounded proof and report hashes](fixtures/gewyvern_capture_recovery_linux_x86_64_20261104.json).

This fixed a lifecycle gap: the tracepoint link was persistently pinned, unlike
the already fd-owned packet link. After setup it is now fd-owned and unpinned.
Owned worker error returns, SIGABRT and SIGKILL all detached both exact kernel
link IDs. Normal error unwinding left no directories; abort/kill each left two
pin directories and an empty cgroup, which the supervisor removed only after
waiting for its child and matching recorded device/inode identities. No core
dump or successful worker export was produced. Fresh capture/replay passed after
each exit and after the loss sequence.

The first trial did not exceed the TCP event budget: 80 connect attempts yielded
80 selected states on this kernel. Increasing to 160 attempts supplied a real
overflow; no counter was fabricated. Failed trial logs remain on Linux. The
campaign sends only owned loopback traffic; it never drops network packets,
terminates unrelated processes or sweeps old resources by name prefix.

This does not prove sustained-load performance, production ring-buffer loss,
supervisor death, host reboot, the pre-ready autoattach/fd-adoption window or a
multi-host/kernel matrix. Trust remains `unverified-local`; no release gate or
status-tensor maturity is promoted.

Three full campaigns passed, including one on final sources. The original
loopback, split-prefix/body-decoy and owned Juice Shop paths also passed again.
Relevant Linux regressions passed 730 unique tests; seven performance benchmarks
were not run. Strict Clippy including test targets, formatting and diff checks
passed. The first documentation-link check preceded creation of the new proof
file and failed; the completed documentation shelf passed on rerun. No owned
pins/cgroups, target container/network or temporary build/check container remained.
The seven unrelated running container IDs were unchanged. macOS received only
520 KiB of small reports and no build artifacts.

## `2026-11-04` Split Prefix And Body Decoy Boundaries

The Docker-free `linux-tcp-capture --http-boundaries` scenario passed repeated
physical-Linux runs. Each captured ten TCP state events and six packet snapshots
(two SYN-ACK origins plus four payload pieces), with zero reported loss and no
unselected socket events. One HTTP 403 status prefix was deliberately split
across two observed packets; a separate HTTP 200 response body began with a fake
`HTTP/1.1 500` prefix. See the [real boundary sample and proof](fixtures/gewyvern_http_boundaries_linux_x86_64_20261104.json).

This exposed a real limitation of the prior packet-local rules: they produced
a 500 candidate from the body and missed the split 403. Those rules now explicitly
label packet candidates, rather than implying a verified response status.
Separate derived evidence assembles only the first thirteen bytes relative to
the peer's captured SYN-ACK sequence plus one. It correctly reports 403 and 200,
keeps anchor/payload fact IDs, and reproduces the result after export replay.
The original packet facts, lengths, sequence numbers and boundaries remain intact.

Unit regressions cover reordered pieces, byte-identical retransmissions,
32-bit sequence wrap, gaps, conflicting overlaps, missing/conflicting origins,
and a zero-length cross-check that otherwise could vacuously pass on a SYN-ACK.
Older samples without a handshake origin remain readable but cannot be silently
promoted to origin-verified results. The container summary moves to schema 2,
separating packet candidates from verified first-response-prefix statuses.
Relevant Linux regressions passed 727 unique tests; seven performance benchmarks
were not run. Strict Clippy including test targets and formatting checks passed.

This is not general TCP reassembly or a complete HTTP parser. Later and interim
responses, Fast Open, TLS, body semantics and vulnerability verdicts are outside
the proof. The unit cases for reordering/retransmission are not claimed as live
network fault injection. All live work stayed on Linux; no release gate or tensor
maturity was promoted. The original loopback and owned Juice Shop paths remain
regression targets, with client I/O separate from kernel-derived evidence.

## `2026-11-04` Kernel Payload Prefix To Gewylang Classification

The container capture path now passed three physical-host runs with an actual
`cgroup_skb/ingress` BPF sampler: ten TCP state events and two nonempty packet
snapshots per run, two reconstructed flows, and zero reported capture loss.
Validation-only Gewylang rules identified HTTP/1.1 403 and 500 from the captured
bytes. Their socket cookies and prefixes matched independently saved client
responses; the unselected HTTP 200 request remained absent. Facts, flows,
reasons, program flows and protocol IR replayed identically. The original
loopback mode also passed. See the [real prefix sample and proof hashes](fixtures/gewyvern_packet_capture_linux_x86_64_20261104.json).

The first attempt exposed a verifier-visible zero-length read bound after LLVM
folding. The sampler now explicitly proves a 1..64-byte read before calling the
helper. That error path removed its owned resources too. Packet and TCP counter
files are separate so one capture cannot overwrite the other's evidence.
Final-source Linux regressions passed 721 unique tests, including two explicitly
enabled socket tests; seven performance benchmarks were not run. Strict Clippy
including test targets and format checks passed. No macOS build or image pull
was used, and no release gate or tensor maturity was promoted.

This remains a bounded validation backend: only two owned private-endpoint
client sockets, ingress IPv4/TCP payloads, 128 events and 64 bytes per prefix.
Every BPF path allows traffic without modification. A temporary cgroup is
removed after restoring the validator's original placement, and the BPF link
is fd-owned. No unrelated process is moved. The sampler records real TCP header
fields; network namespace comes from the correlated kernel TCP state, not a
fabricated PID. Kernel skb snapshots do not imply on-wire packet boundaries.
There is no TCP stream reassembly, TLS decryption, vulnerability verdict,
server-socket attribution or general live-CLI claim. Trust is `unverified-local`.

## `2026-11-04` Container Request To TCP Flow Correlation

The fixed `linux-tcp-capture --juice-shop` mode passed three independent runs on
the same physical Ubuntu `7.0.0-42-generic` host. Each preserved file-guard HTTP
403 and SQL-error HTTP 500 responses, matched ten kernel TCP state events to two
client sockets and reconstructed flows, and excluded a third HTTP 200 request.
Every run reported zero dropped events and replayed identical facts, flows and
reasons. The [real sample and hashes](fixtures/gewyvern_container_capture_linux_x86_64_20261104.json)
retain the cookie/tuple/netns/time/fact-ID joins. The original loopback mode also
passed again after sharing the explicit address-scoped capture backend.
Relevant Linux regressions passed 707 unique tests, including explicitly enabled
TCP/Unix input tests, and targeted strict Clippy passed. Seven performance
benchmarks were not run. The code and raw sample hashes were cross-checked;
only small reports/HTTP evidence were copied to
`target/validation/container-capture-20261104/` on macOS, with no local build.

The first attempt stopped when this Docker internal network did not publish the
requested host port. Isolation was retained: the final path publishes no ports
and connects only to the inspected target IP from its owned bridge gateway.
The second attempt caught chunked HTTP error responses; bounded, strict chunk
framing is now supported, and raw client responses are saved before parsing.
Failed-run logs are retained. The dedicated container, network and BPF pins
were removed on success and both error paths; unrelated services were not used.

The client observations are kept in a separate correlation report. No HTTP
packet facts or PID lineage are synthesized into the kernel export. This is a
bounded client-to-container evidence chain, not BPF payload classification or
vulnerability detection. Sustained load, server-side socket attribution and
multi-host/kernel acceptance remain unproven; trust stays `unverified-local`.

## `2026-11-04` Real TCP Capture And Replay

The same physical Ubuntu x86_64 host (`7.0.0-42-generic`) passed three independent
`linux-tcp-capture` runs: each recorded seven real kernel TCP state events,
reconstructed two owned flows, reported zero dropped events and excluded the
unselected decoy socket. Established, half-closed and closed snapshots replayed
with identical facts, flows and reasons. See the
[captured sample and proof hashes](fixtures/gewyvern_tcp_capture_linux_x86_64_20261104.json).

This uncovered and fixed two product bugs:

- Flow reconstruction treated TCP state numbers as ordered liveness. In
  particular `CLOSE_WAIT` was prematurely terminated. Terminal states are now
  explicit; reconnecting on the same socket clears stale termination evidence.
- TCP fact export omitted both IP addresses and replay silently replaced them
  with zero. New exports preserve all 16 address bytes. Legacy files without
  addresses remain readable; present but malformed address arrays are rejected.

The initial live runs also exposed the host bpftool's nested BTF output format;
the adapter now handles it without guessing untyped raw bytes. Failed-run logs
are retained, and run-owned BPF pins were cleaned on failure as well as success.
Compilation and tests stayed on Linux; no macOS build or image pull was needed.
The final relevant regression set passed 679 unique tests, including explicitly
enabled TCP/Unix input tests, plus targeted strict Clippy. Seven performance
benchmarks were not run and are not counted as passes. Only small reports and
capture JSON were copied to `target/validation/tcp-capture-20261104/` on macOS.

This proves the bounded owned-socket kernel-event-to-runtime path. It does not
prove HTTP payload analysis, vulnerability detection, PID lineage, general live
CLI capture or container-target request correlation. The HTTP 204 was observed
by the test client, not inferred by Gewyvern. Trust stays `unverified-local` and
no status-tensor maturity or release gate was promoted.

## `2026-11-04` Post-Split Linux Field Lab

The current working tree passed its first post-split core validation campaign on
one physical Ubuntu x86_64 host running `7.0.0-42-generic`. Compilation, regression
tests and process-level scenarios ran in a resource-bounded Rust 1.98.0 container
on that host; actual BPF attachment ran on the host itself. No macOS compilation
or image pull was used. See the [bounded proof record](fixtures/gewyvern_field_lab_linux_x86_64_20261104.json).

- All 361 protocol packages passed registry validation; high-frequency/mixed-flow,
  debugger-cross, runtime-operator, runtime-lifecycle and socket/full-scan field
  smoke passed. The latter runtime suites include malformed-input recovery.
- 138 relevant unit/integration tests and targeted strict Clippy passed on Linux.
- Cached Juice Shop, FTP and LDAP targets preserved HTTP 403/SQL-error 500, FTP
  530/server denial, and LDAP 49/server bind-denial evidence respectively. Each
  target also passed tracepoint, kprobe and dedicated-interface TC attach checks.
- The lab entrypoints now require an explicit existing `GEWY_CONTAINER_TC_DEVICE`
  before Docker effects. A run-owned dummy interface replaced automatic primary
  route selection; missing targets were rejected by all three entrypoints.
- Target containers and the dummy interface were removed. Existing non-lab
  containers, the default route and non-transient qdisc state were unchanged.

Initial isolated-container failures came from missing cached test dependencies
and a non-writable default HOME. Fetching the locked dependencies and supplying
a dedicated writable HOME resolved them. The cached Rust image lacked Clippy;
it was installed in a temporary checking container, not on macOS or the host.
The host's default sudo-rs rejected a legacy sudoers wildcard rule; this run used
the existing password-authenticated `sudo.ws`, without changing system policy.

This proves target-side evidence preservation plus same-host attach capability,
not direct vulnerability classification or correlation of the target requests
into Gewyvern's eBPF-derived session output. `resilience-roundtrip` generated
helpers only and is not counted as live fault injection. Sustained-load/loss/tail
latency measurements, full external-engine fault injection and a second host or
kernel remain open. No status-tensor maturity or release gate was promoted.

Full evidence and build caches remain in the remote dedicated Gewyvern workspace;
only small top-level reports were copied to `target/validation/field-lab-20261104/`.
The pinned target image digests in the proof make the cached lab reproducible
without relying on a future `latest` tag.

## `2026-07-18` Linux Publication-Hardening Finding

A physical Ubuntu `6.17.0-35-generic` run exposed a Linux-only ownership drift
in the eBPF loader that macOS compilation could not see. After changing the
probe API to borrow dynamic plan strings and own only emitted failure evidence,
the complete remote validation passed: Linux x86_64 release build, atomic
DEB/RPM publication, strict manifest verification, package/runtime smoke, and
tracepoint, kprobe, and tc eBPF attach. The retained failed workspace was
removed after the successful rerun; synchronized evidence remains under
`target/validation/remote-linux-host-validation`.

The follow-up added a remote Linux all-target compile phase. Its first run
showed that an unanchored rsync `tests/` exclusion had removed Etragon's nested
inline-test module; anchoring the exclusion to the repository root preserved
nested crate/application tests without syncing the root integration shelf. The
corrected physical-host run passed the compile phase and the complete release
path, and the temporary failed workspace was removed.

Because the root integration shelf is only about 1.6 MiB and contains the
Linux-only eBPF tests, it is now synchronized as well. The first complete
compile found three stale borrowed-string assignments in `linux_smoke_tdd`;
after converting them to owned IDs, the full root and nested test targets plus
the release/package/runtime/eBPF path passed on the physical host.

Remote preflight evidence now also pins bounded first-line toolchain identity.
The verified host reported Rust/Cargo `1.95.0`, dpkg-deb `1.22.6`, and
RPM/rpmbuild `4.18.2`; the same values are retained in the latest eBPF history
entry so later failures can be compared against environment drift.

Strict shared parsing of remote preflight, artifact, and eBPF key/value evidence
then exposed that human attach summaries had been mixed into the eBPF stdout
protocol. Redirecting those summaries to stderr preserved operator visibility
while making stdout machine-only. The physical-host rerun passed with a clean
five-entry history and five successful eBPF outcomes.

Remote build, package-smoke, and runtime-smoke timings are now mandatory strict
evidence rather than best-effort files. The physical run produced complete,
canonically ordered finite timing sets for all core phases (with unpack refresh
remaining the only optional cache phase) and completed with six consecutive
successful eBPF outcomes.

## `2026-07-10` Findings Inherited From `1.0.0`

### 1. The Default Release Gate Now Passes As One Routine

The current release-style entrypoint now passes in one run:

- `cargo run --quiet --bin gewyvern_validate -- release-gate --skip-build`

That green path includes:

- packaged release validation in default `deb+rpm` mode
- the three-module stack smoke
- pathological container validation

This is stronger than a collection of isolated green commands because it proves
the current orchestration order also holds up.

The current release-facing artifact trail is also easier to preserve now
because each successful `release-gate` run refreshes:

- `target/validation/release-gate-artifacts.json`
- `target/validation/release-gate-artifacts.txt`

Those two files are the compact index of which release shelves were present at
the time, including optional high-signal evidence such as
`target/validation/juice-shop-container`.

### 2. Packaged Linux Validation Is Green Across Both Package Families

The current packaged release routine is green in default mode through:

- package install smoke
- packaged runtime validation
- packaged protocol validation
- packaged operator-path validation

That means the active tree's native artifacts are usable not only as local
build outputs, but as real installed runtime inputs across both `deb` and
`rpm` flows.

### 3. The Multi-Project Stack Now Holds Up Under Resilience Checks

The current Docker collaboration smoke now passes through:

- two `gewyvern` runtimes
- one nearby `etragon` sidecar
- one `leserpent` control plane

The observed green outputs include:

- `etragon-status-ok`
- `etragon-output-ok`
- `summary-ok`
- `runtimes-ok`
- `gw-a-resilience-ok`
- `gw-b-resilience-ok`
- `gw-b-health-degraded-ok`
- `gw-b-resilience-degraded-ok`

This is currently one of the clearest signals that the monorepo collaboration
story is not only documented but operational.

### 4. Pathological Ingest Currently Degrades And Recovers Correctly

The current pathological container gate now passes with all intended bad-input
classes:

- truncated JSON
- empty disconnects
- slow-drip incomplete JSON
- oversized fact lines

The important current finding is not merely that the runtime "survived". It is
that degraded health, degraded resilience, post-fault analysis, and log
evidence all remain observable after the bad clients run.

### 5. Dependency Vulnerability Checks Are Currently Clean

The current release-ready security checks are green for:

- Rust via `cargo audit`
- Leserpent NuGet packages via
  `dotnet list apps/leserpent/src/Leserpent/Leserpent.csproj package --vulnerable`
- Leserpent frontend dependencies via `npm audit`

That closes one of the last release-checklist items that should not remain
implicit before a `1.0` push.

### 6. A Practical Linux Target-Lab Shelf Now Exists

The current Linux host validation work now also has one practical target-side
lab shelf through:

- `cargo run --quiet --bin gewyvern_validate -- juice-shop-container-validation`

The observed green run on `kyuubiki-lab` preserved:

- a file-guard style `403` response carrying
  `Only .md and .pdf files are allowed!`
- a SQL-style `500` response carrying `SQLITE_ERROR: incomplete input`
- same-host `linux-attach-smoke`
- same-host `linux-kprobe-smoke`
- same-host `linux-tc-smoke`

This matters because it is stronger than a synthetic protocol demo while still
being honest about the current product shape:

- `gewyvern` preserved suspicious target evidence
- Linux attach proof still held on the same host
- the result is not yet a claim of direct web-vulnerability classification

## Historical Stable Findings From `0.15.x`

### 1. Registry Validation Is Fully Green

At that point, the built-in protocol registry contained `90` package entries,
and the entire scanned registry passed:

- machine-facing `gewyc envelope --json` validation
- `gewyvern --scan-all --json --summary-only`

This means the current stable protocol shelf is no longer drifting at the
compiler/package level.

### 2. `0.15.0` Native Artifacts Drove The Validation Path

The packaged container path is no longer relying on stale historical artifacts.

Fresh `0.15.0` native packages were rebuilt from the then-current source tree and
then used as the input for the packaged validation chain:

- `target/packages/gewyvern_0.15.0-1_arm64.deb`
- `target/packages/rpm/gewyvern-0.15.0-1.aarch64.rpm`

This matters because an earlier validation pass could still succeed while
quietly exercising an older `0.10.0` package set.

That ambiguity was removed for the `0.15.x` line and remains useful context
for later release validation.

### 3. Packaged Linux Protocol Support Works After Real Install

Both native package families now pass packaged protocol validation inside clean
containers:

- Debian-family install via `.deb`
- RPM-family install via `.rpm`

The packaged validation path now covers:

- `DNS`
- `HTTP`
- `TLS`
- `HTTP/3`
- `QUIC`
- `SSH`
- `SOCKS5`
- `MySQL`
- `PostgreSQL`
- `SMTP`
- `LDAP`
- packaged `--scan-all`

This matters because it confirms that installed asset lookup, protocol registry
discovery, and packaged CLI behavior are working outside the development tree.

### 4. Packaged Standalone Runtime Works In Clean Linux Containers

Installed `.deb` and `.rpm` packages now pass real packaged runtime validation:

- packaged `--serve`
- packaged socket ingest
- packaged `/health`
- packaged `/v1/latest/summary.json`
- packaged `/v1/latest/analysis.json`
- packaged `/v1/latest/export.json`

Malformed ingest was also exercised without killing the packaged service loop.

That gives us a stronger signal than unit tests alone that the standalone
runtime shape survives real install workflows.

### 5. High-Value Operator Paths Already Look Conservative And Coherent

Packaged operator-path validation in clean Linux containers now covers:

- `DNS -> QUIC -> HTTP/3`
- `DNS -> TLS -> HTTPS CONNECT`
- `DNS -> SOCKS5 -> HTTPS CONNECT`
- `DNS -> TLS -> Postgres`
- `DNS -> SMTP`

The current important observation is not that all of these paths land in strong
final diagnosis.

The important observation is that they land in coherent, non-wildly-drifting
states:

- DNS remains a conservative advisory path
- TLS and HTTPS CONNECT remain healthy-but-advisory paths
- QUIC, SOCKS5 auth, PostgreSQL query, and SMTP session remain
  `missing_transition` paths with `collect_more_runtime_evidence`

That is a good prelaunch shape for a standalone debugger: the runtime is
preferring stable conservatism over premature collapse.

### 6. The Release Validation Path Now Holds Up Under Default `deb+rpm` Mode

The release-style compatibility layer exposed one real scripting bug during
this validation cycle:

- `cargo run --quiet --bin gewyvern_validate -- release-container-check`
- `cargo run --quiet --bin gewyvern_validate -- container-validation-summary`

In default `deb+rpm` mode, the underlying wrapper path could trip `set -u` because it
expanded an empty `mode_args` array directly.

That is now fixed, so the native release path can be used as a real release
entrypoint instead of only the explicit `--deb` / `--rpm` submodes.

### 7. A Release-Style Packaged Linux Checklist Already Passes

The current release-style container validation path now passes as one
deliberate checklist run across both package families:

- package install smoke
- packaged runtime validation
- packaged protocol validation
- packaged operator-path validation

This matters because it is stronger than saying “individual scripts look good”.

It means the packaged Linux path can already be exercised as one release-minded
routine, not only as disconnected local checks.

### 8. HTTP/3 Validation Expectations Are Now Aligned With Current Guidance

This validation cycle also exposed one important expectation drift:

- the current `http3 request` packaged path now lands in
  `operator_guidance_action = "safe_to_escalate_protocol_signal"`
- the older container assertions still expected
  `operator_guidance_action = "manual_review"`

The implementation and the focused HTTP/3 tests already agreed with the newer
behavior. What was stale was the packaged validation expectation.

That mismatch is now corrected, so the container suite reflects the current
diagnosis semantics instead of an older advisory-only assumption.

### 9. The Three-Module Stack Already Works In Containers

The current collaboration topology:

- `leserpent -> many gewyvern`
- `etragon <-> one nearby gewyvern`

now passes a real Docker smoke through:

- two `gewyvern` runtimes
- one nearby `etragon` sidecar
- one `leserpent` control plane

The stack smoke currently verifies:

- both `gewyvern` runtimes publish latest snapshot state
- `etragon` publishes additive output with augmentations
- `leserpent` can register both runtimes
- fleet summary reflects the paired sidecar correctly
- runtime detail reflects both plain and sidecar-backed nodes correctly

This is one of the highest-signal findings in the current line, because it
shows that the collaboration model is not only documented; it already works in
an isolated container environment close to the intended topology.

## Current Conservative Findings

### 1. Some “Denied” Demo Entries Do Not Yet Produce Strong Denial Semantics

Current packaged and local synthetic demo validation shows that entries such as:

- `socks5 auth-denied`
- `socks5 auth-connect-denied`
- `smtp rcpt-denied`
- `smtp data-denied`

still resolve to:

- `primary_failure_basis = "missing_transition"`
- a DNS/setup-oriented failure posture
- `operator_guidance_action = "collect_more_runtime_evidence"`

instead of a stronger denial-style diagnosis.

For the current line, this is treated as a conservative result rather than a
bug, because it avoids over-claiming on synthetic evidence that does not yet
drive the path far enough.

It does mean that these demo entries should currently be read as:

- “do not overtrust strong denial semantics here yet”

rather than:

- “this path is already a rich negative diagnosis oracle”

### 2. Packaged Negative-Path Validation Currently Focuses On Non-Overcollapse

The strongest current negative-path guarantee in packaged validation is:

- denial-style demo entries do not over-collapse into stronger claims when the
  evidence is still only setup-incomplete

That is useful and intentional, but it is not the same thing as saying:

- every negative demo path already yields a strong, human-like final diagnosis

## Strict Remote Evidence Consumption

The validation CLI consumes synchronized Linux-host evidence with
the same fail-closed posture used by the producer. Key-value evidence has a
shared bounded unique-key codec, phase timings require complete finite schemas,
and local history JSON and recent-history text have explicit file and record
limits. Human and JSON summaries reuse one parsed value, so they cannot disagree
because of a second read.

The latest physical Linux package, runtime, and eBPF run completed successfully
before this consumer-only hardening and extended the retained eBPF trend to
`7/7`. The hardened consumer is additionally covered by the real summary
fixture and malformed, duplicate, unknown, oversized, overlong, and
control-character negative tests.

## Non-Vacuous Leserpent Security Proof

The Leserpent parity/recovery shelf now executes the .NET control-plane security
project as a first-class proof suite instead of relying on a manual release
command. Its parser requires one internally consistent nonzero `Passed!`
summary and locked, proof-local build artifacts. Current macOS arm64 and
physical Linux x86_64 runs both completed 13 suites with 231 observed tests and
155 invariants; the xUnit contribution was 72 passed, zero failed, and zero
skipped. The Linux summary binds this result to kernel `6.17.0-35-generic`,
Rust/Cargo `1.95.0`, and .NET `10.0.109`. Proof-local .NET artifacts were
removed after evidence capture.

The shelf now removes its known summary, index, and suite logs before starting.
A failed rerun therefore cannot leave an earlier green summary available as if
it described the attempted run.

## Practical Read Of The Current Line

The current `2.9.x` line inherits strength in these areas:

- protocol/package shelf is stable
- current tree-native artifacts are the ones being exercised
- packaged standalone runtime works
- packaged high-frequency protocol families work
- packaged operator paths stay conservative and coherent
- packaged Linux release-style validation can run as one checklist in default
  `deb+rpm` mode
- the current three-module collaboration topology already works in Docker
- pathological ingest validation currently preserves degraded-but-live runtime
  behavior
- dependency vulnerability checks are currently green across Rust, .NET, and
  frontend lockfiles

The current line should still be read cautiously in these ways:

- some synthetic “denied” entries are still setup-shaped rather than richly
  denial-shaped
- the runtime is currently more trustworthy as a conservative diagnosis engine
  than as an aggressively collapsing one

That is still a good prelaunch posture.

It is much safer for first release validation than a system that appears more
confident than its evidence really supports.

## Visible Postlaunch Follow-Ups

These items are already visible, but they should stay out of the prelaunch
line unless field validation shows drift rather than conservatism.

### 1. Richer Negative-Path Semantics For Denied Demo Entries

Observed today:

- `socks5 auth-denied`
- `socks5 auth-connect-denied`
- `smtp rcpt-denied`
- `smtp data-denied`

currently stay in a setup-shaped conservative posture:

- `primary_failure_basis = "missing_transition"`
- DNS/setup-oriented stage selection
- `operator_guidance_action = "collect_more_runtime_evidence"`

This is not a prelaunch blocker because it avoids false strong conclusions.
It is still worth revisiting after launch so these entries can eventually carry
stronger denial semantics when the synthetic path genuinely drives far enough.

### 2. Stronger Failure-Oriented Packaged Operator Paths

Observed today:

- packaged operator-path validation is strong on conservative mixed/setup paths
- it is still thinner on richly denial-shaped packaged paths

This is not a prelaunch blocker because the more important guarantee is that
packaged installs behave coherently and do not invent overconfident conclusions.

### 3. Better Separation Between Advisory Paths And Stronger Final Diagnoses

Observed today:

- the runtime is more trustworthy as a conservative diagnosis engine than as an
  aggressively collapsing one
- this is good for launch trust, but it leaves some demo paths more advisory
  than an operator may hope

That is still the right prelaunch posture. After launch, high-value protocol
families can be revisited one by one to decide where stronger final diagnoses
are actually justified by evidence.

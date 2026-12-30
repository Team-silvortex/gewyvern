# Live Linux UDP Capture

The formal `gewyvern` CLI can start its own bounded eBPF UDP producer. This is
not demo input, socket ingest or the validation collector. `--serve` repeatedly
consumes it and publishes independent analysis windows through the existing
runtime API. Capture is explicit, never enabled by installing the program.

## Prerequisites And Scope

For DNS, see [UDP truncation versus a real TCP retry](live-dns-tcp.md)
or [check a saved export against status.json](dns-evidence.md).
For mDNS, see [Avahi probes, ordinary queries and unsolicited announcements](live-mdns.md).
For Syslog, see [outbound UDP header counts and sample boundaries](live-syslog.md).
For SNMP, see [read results, timeouts and private packet exports](live-snmp.md).
For DHCPv6, see [client capture and Reply attribution](book/reference-dhcpv6-surface.md)
or the [Linux qualification runbook](live-dhcpv6-qualification.md).

- Linux with cgroup v2, BPF ring buffers, cgroup BPF links and the required
  socket/netns-cookie helpers. The dated x86_64 proofs include 7.0.0-42 and
  7.0.0-43; the [archive recovery checks](production-udp-offload-service.md#changing-retention-between-evictions)
  ran on 7.0.0-44. These do not establish a minimum supported kernel or
  qualify a second physical host.
  An explicit verifier rejection of `bpf_get_netns_cookie` for `cgroup_skb`
  is reported as `capture_netns_cookie_unsupported` (exit 1, not retryable
  on the same configuration). There is no namespace-free fallback. Other
  load errors, including an unqualified `EINVAL`, do not establish this cause.
  The standalone UDP CLI owns libbpf logging for the duration of a
  `--json` capture. On this startup failure stdout is empty and the entire
  stderr stream is one JSON error document, not a diagnostic log followed
  by a JSON line. Text mode and the embedded collector do not change the
  process-wide print callback.
- `/usr/bin/clang` with the BPF target, Linux/libbpf development headers and
  `libbpf.so.1` providing `ring_buffer__consume_n`, `bpf_program__set_log_buf`
  and, for JSON mode, `libbpf_set_print`. The embedded product source is
  compiled at startup in a private temporary directory, with a 30-second
  deadline. No repository checkout, shell, Python, Node or Docker is needed
  by the collector. This is not yet a precompiled portable BPF-object package.
- Root or appropriately provisioned BPF/cgroup privileges. The field test uses
  root; a least-privilege capability profile has not been certified. Do not
  grant an arbitrary CLI unrestricted passwordless sudo.
- An existing canonical, non-root directory below `/sys/fs/cgroup` and one UDP
  port. Use the workload's cgroup, not the collector's. Workload sockets must
  belong to the selected hierarchy; moving a process after socket creation
  does not prove coverage. Capture does not move processes or create scopes.
- Existing trusted parent directories for absolute output/status paths. Do
  not share output or runtime-state paths between separate collectors.

Only direct UDP is accepted: IPv4 with a valid header length or IPv6 immediately
after its base header. The observer always allows the original packet. It does
not intercept, modify or block traffic. Source or destination UDP port may
match; both endpoints inside the scope can produce two hook observations for
the same datagram. Counters count observations, not deduplicated wire packets.
Real duplicate deliveries remain separate observations. The [bounded netem check](production-udp-network.md#delay-duplication-and-reordering)
verifies multiplicity and per-socket directional sequences under delay and
reordering; it does not establish a global wire order or transaction de-duplication.

The [private veth check](production-udp-network.md) verifies IPv4/IPv6 datagrams
that the kernel fragments and reassembles around these hooks. This does not
change the direct-header parser restriction or add product-owned reassembly;
raw fragments and arbitrary extension chains remain unsupported.

Private event ABI v2 normalizes explicitly identified direct UDP L4 GSO/GRO into
2..16 logical datagrams, each carrying aggregate provenance. It requires kernel
BTF and read-only SKB cast kfuncs; without those capabilities ordinary UDP still
works and offload remains explicitly unsupported. Tunnels, UFO, FRAGLIST and
other combined offload flags, over-limit groups and inconsistent geometry are
rejected, counted in `kernel.unsupported`, and mark capture incomplete (exit 3).
Unrelated ports are excluded first. These are derived segment observations,
not separate wire timestamps or proof of application delivery. See the
[real offload boundary and normalization](production-udp-offload.md).

The [segment provenance contract](production-udp-offload.md#prepared-segment-contract)
uses a distinct import/export wire tag; ordinary packet JSON is unchanged.
The [whole-group staging and replay rules](production-udp-offload.md#group-admission-and-replay)
prevent partial normalized groups from crossing publication windows. Ring loss
and received-but-rejected incomplete members remain separate, reconciled counts.

## Start And Consume

Replace the example cgroup with the workload's actual existing cgroup, and use
a private output directory you have already created:

```bash
sudo gewyvern --capture-cgroup /sys/fs/cgroup/system.slice/example.service \
  --capture-udp-port 53 --capture-seconds 30 --protocol dns --entry udp \
  --json --out /var/lib/gewyvern/capture/export.json \
  --capture-status /var/lib/gewyvern/capture/status.json
```

Continuous service mode, with a loopback runtime API:

```bash
sudo gewyvern --serve \
  --capture-cgroup /sys/fs/cgroup/system.slice/example.service \
  --capture-udp-port 53 --capture-window-ms 1000 \
  --capture-max-facts 4096 --capture-ring-kib 1024 \
  --protocol dns --entry udp --json \
  --out /var/lib/gewyvern/capture/export.json \
  --capture-status /var/lib/gewyvern/capture/status.json \
  --api-socket 127.0.0.1:9100
```

The API's `/v1/latest/export.json` includes the same `capture` metadata.
Running windows update the in-memory API and atomic `--out`/status files;
the full persisted API tree and history are saved only at terminal publication.
This avoids copying the entire protocol catalog and report tree every window.
For continuous Linux capture, one `run_id` uses one snapshot of protocol
descriptions. Changing a registry on disk does **not** change the current
run's export annotations, target reports, protocol API or terminal archive.
Stop and restart the collector to pick up new descriptions. The snapshot
holds metadata, not packets; it does not reload rules or change hooks.
After SIGKILL, the persisted API tree may describe an older run; the explicit
output/status files and process liveness are the recovery inputs, not an assumed
complete historical archive. Ordinary external-fact socket sessions keep their
existing persistence policy.
Existing remote-API authentication restrictions still apply. A process manager
can supervise this explicit `--serve` command; the separately provisioned
`gewyvern-service-v1` TLS API launcher does not implicitly enable capture or
invent a workload scope. It now supports an explicit installation-bound capture
plan as described below. The Leserpent deployment UI/control-plane selection
surface remains a separate integration boundary.

### Capture Publication Identity

Since 2.9.5, a capture publication adds the same optional
[`capture_binding`](../crates/gewyvern-capture-contract/src/lib.rs) to
`/health` and `/v1/latest/meta`. Terminal API `meta.json` carries it too.
It has `schema_version: 1`, the collector `run_id`, an opaque `generation`
(32 lowercase hex digits), and `export_sha256` (64 lowercase hex digits)
over the exact bytes of `/v1/latest/export.json`. Do not reserialize the JSON
or substitute the CLI output stream. Neither the export nor the raw status
file needs a format change. Non-capture responses omit the binding.

The generation changes on each publication, even within one millisecond
or for identical content. Test equality, not order. It is **not** the
archive recovery nonce, a signature or a host ID. The server replaces one
in-memory snapshot containing both counters and export and pins it for
terminal persistence. Separate file reads and separate requests are not
a transaction: [check before and after](leserpent-2-roadmap.md#saved-source-records)
and reject a changed generation or mismatched digest. Leserpent's
[authorized reader](leserpent-2-roadmap.md#authorized-session-reads) performs
both checks without requiring manually prepared files.

While a collector is running, `/health` may also supply
`capture_clock_ms`. This is a fresh reading in the **event** clock domain:
the same attachment-time Unix anchor and monotonic delta as a fact, floored
to milliseconds. A later wall-clock change does not re-anchor the run.
It is not snapshot publication time (`updated_unix_ms`), a synchronization
claim or a measurement of clock drift. This optional field can change
between reads of the **same** generation. It is outside the binding and
is not saved in metadata, status or exports. [Leserpent](../LESERPENT.md#read-the-timeline)
can still read older publications without estimating a clock offset.

### Window Limits

Without `--protocol` or `--dsl`, capture uses the UDP debug template. Non-UDP
templates and conflicting socket/demo/scan modes are rejected. Only the UDP
packet fragment is supplied; route, lineage, QUIC and other fragments remain
explicitly unavailable rather than silently advertised as attached.

`--out` is atomically replaced with the **latest independent window**, not an
append-only archive. The final window can be empty. `--serve --max-sessions N`
includes the final window in its limit; `--capture-seconds` can also bound a
service run. Without `--serve`, facts accumulate within the selected capacity
until duration or a graceful stop. Bounds:

| Option | Default | Accepted range |
| --- | --- | --- |
| `--capture-window-ms` | 1000 | 10..60000 |
| `--capture-max-facts` | 4096 | 1..65536 per window |
| `--capture-ring-kib` | 1024 | power of two, 4..16384 |
| `--capture-seconds` | required for one-shot | 1..86400 |

The service measures `--capture-window-ms` from the previous window cut.
After any initial API publication, the reader continues draining the kernel
ring while one worker analyzes and publishes the previous window. At most
**one active window and one outstanding publication** can coexist. Each
window has its own unchanged fact limit. This bounds queued work, not total
process RSS: rendering, the current API snapshot and readers also use memory.

If the writer is still busy at a cut, the active window stays open. Excess
facts count toward `userspace_dropped`; the ring can still overflow separately.
The next cut occurs when the previous publication is confirmed, without a
catch-up burst. This is a best-effort cadence, not an event-time partition.
Files and the API report the counters at a **published cut**, not a live
read of the ring. A graceful stop detaches and drains before waiting for
the outstanding write; the terminal publication is last. A blocked writer
can therefore still delay exit, and a failed write is not a successful stop.

There is no cross-window transaction continuation or historical packet archive.
Consume each window externally if history is required. Capture stores at most
128 actually observed payload bytes, full IP length, address family, ports,
socket cookie and a run-local namespace ID. Full IP endpoint addresses and
kernel namespace-cookie mappings are not retained in packet facts. No PID or
authenticated process lineage is inferred; exports remain `unverified-local`.

## Loss And Recovery

For the installed TLS service, see [installed UDP service](installed-udp-service.md).

`capture.schema_version = 1`; exact 64-bit counters are decimal strings. They
are cumulative within a `run_id`, while export facts belong to one window:

- `kernel.matched`: admitted logical datagrams before ring reservation, including
  each planned normalized segment rather than one count for its aggregate.
- `kernel.ring_dropped`: ring reservation failures or discarded failed loads.
- `kernel.unsupported`, `malformed`, `no_cookie`: rejected observations before
  usable facts. Unsupported headers can prevent port inspection, so these are
  conservative scope-level diagnostics, not necessarily selected-port loss.
  A post-reservation load failure also increments `ring_dropped`; categories
  must not be blindly added together.
- `received`: ring records consumed; `retained`: facts admitted to bounded
  analysis windows, **not proof of durable archival**.
- `userspace_dropped`: record refused by the fact budget, including all members
  of an atomically refused offload group even if a later window frees capacity.
- `decode_rejected`: unusable ABI/framing/identity record or received member of
  an invalid/incomplete/expired group; this does not always mean malformed wire data.

Pending offload members are received but not yet retained or rejected. Their
fixed two-second reservation expires even with no new traffic; empty publications
neither release it early nor renew it. The [idle expiry proof](production-udp-offload-service.md#idle-expiry-and-capacity-recovery)
checks this distinction, capacity recovery and exact kernel/userspace accounting.
The bounded 4,096-ID history also retires old pending/closed groups without
allowing late tails to reenter. The [rollover proof](production-udp-offload-service.md#aggregate-history-rollover)
checks 10,244 real groups in one process; its paced memory/CPU samples do not
establish long-term leak freedom or peak capture performance.

Running snapshots are not globally atomic. On graceful shutdown, links are
detached first, the remaining ring is drained within two seconds, and
`final_accounted` requires both exact equations:

```text
received + kernel.ring_dropped = kernel.matched
retained + userspace_dropped + decode_rejected = received
```

`incomplete = true` on loss or failure. A reconciled run can still be incomplete.
Conversely, a complete capture does not prove delivery: packets may be dropped
after an egress hook or before reaching a selected ingress hook. Application
timeouts are not collector-drop counters. The [isolated network-loss check](production-udp-network.md#network-loss-and-recovery)
verifies both sides of this distinction without inventing remote reception or
claiming automatic root-cause classification.
The [native send-error check](production-udp-network.md#send-errors-and-socket-recovery)
also verifies that local `EMSGSIZE` produces no invented UDP packet and a closed
remote UDP port produces client egress without invented server ingress. Native
error-queue evidence is independent of this UDP-only collector; an absent fact
alone does not identify the cause, and complete capture does not mean a send
or request succeeded.
Even ingress does not guarantee an application read: the [receive-pressure check](production-udp-receive-pressure.md)
observes packets before the socket queue drops them, and preserves packet length
when the application copies only a truncated prefix. Native socket-drop counters
are independent test oracles, not product telemetry or collector-drop counters.
Successful complete stops return 0; accounted but incomplete stops return 3;
runtime/startup failures return 1 and invalid CLI input returns 2. Monitor the
capture status/export, not only protocol findings. Use a supervisor policy that
does not silently interpret exit 3 as complete evidence.

SIGINT/SIGTERM detach, drain, publish and update status. Removing/replacing the
scope or losing the output path fails closed and releases owned attachments.
If the export remains writable but the status file cannot be replaced, the CLI
returns 1 (`capture_status_write_failed`). It detaches, drains and tries to
mark the writable export `failed` and `incomplete`; it does not remove the
obstruction. The API does not archive a successful window before its export
and status writes both succeed. These are separate atomic files, not one atomic
transaction. See the [status repair field test](production-udp-offload-service.md#status-write-failure-and-repair).
If both outputs become read-only after a successful window, exit 1 leaves
both files stale, even if they still say `running`. Check stderr for
`output_write_failed` and the secondary status write diagnostic. Repair the
paths and restart; require a **new** `run_id` before treating the files as
live. Only independently writable API storage can supply a terminal snapshot
in the [tested configuration](production-udp-offload-service.md#both-outputs-read-only).
If that API store is also read-only, the final error message includes
`[snapshot_persist_failed]`. Persisted latest can still be an **older run's**
clean stop: match its `run_id` rather than treating it as this run's terminal
status. [Linux three-destination fault and repair](production-udp-offload-service.md#api-state-and-both-cli-outputs-read-only).
An advisory inode lock excludes a second cooperating collector on the exact
same cgroup, not overlapping ancestor/descendant scopes or unrelated BPF tools.
Links are process-owned and unpinned: SIGKILL releases them, and a fresh run can
start. SIGKILL/host failure cannot flush pending facts or final counters; stale
status may still say `running`. Verify process liveness and `run_id`; never
claim the previous run is complete or resumed. The [offload service check](production-udp-offload-service.md)
verifies same-socket restart, fresh run identity and no downtime backfill after
SIGKILL, together with cross-window groups and atomic budget refusal.
[Installed systemd recovery](systemd-udp-recovery.md) separately verifies
automatic restart. Killing the collector during startup compilation is a
different case and is not covered by those results.

## Reproduce The Linux Check

For empty/short/large payloads, unconnected client/server sockets and descendant
cgroup coverage, see [packet and socket boundary checks](production-udp-boundaries.md).
For cross-namespace interface identity and kernel fragmentation/reassembly,
see [private MTU-1500 network checks](production-udp-network.md).

Build without root, then run only the named ignored test with privileges:

```bash
cargo test --locked --test production_capture_linux_tdd --no-run
sudo env GEWY_PRODUCTION_CAPTURE_OUT=/tmp/gewy-production-new-run \
  GEWY_CAPTURE_SERVICE_COUNT=3000 \
  target/debug/deps/production_capture_linux_tdd-<build-hash> \
  --ignored --exact production_capture_cli_lifecycle_and_loss --nocapture
```

Use the executable path printed by Cargo and a new output directory. `bpftool`
is a test-only prerequisite for checking detachment. The test's native IPv4/IPv6
loopback DNS-shaped peers are byte-checked, not a full DNS server conformance
test. It exercises startup, sustained consumption, API, scope exclusion,
overflow/resume, user limits, graceful/forced exit, output failure, scope removal
and restart. TCP capture, IPv6 extensions/fragments, jumbograms, checksum
verification, pre-hook reassembly, high-throughput performance and hour-scale
production-service retention remain separate gates.

### Continuous CLI Pressure

For measured results, including losses and the distinction between CLI
publication and batch completion, see the
[Linux comparison with 2.9.6](performance-baselines.md#linux-continuous-capture)
and the separate [synchronous vs bounded working builds](performance-baselines.md#bounded-udp-publication).
In the latter, the bounded reader reduced ring loss in short overloads
without consistently improving total loss or publication latency.

Use an isolated Linux host or VM. To exercise the same **running CLI** across
a forced ring overflow and recovery, use a fresh directory and replace
`BUILD_HASH` with the hash in the release test executable printed by Cargo:

```bash
cargo test --release --locked -p gewyvern --test production_capture_linux_tdd --no-run
sudo env GEWY_SERVICE_PRESSURE_OUT=/tmp/gewy-service-pressure-new \
  target/release/deps/production_capture_linux_tdd-BUILD_HASH \
  --ignored --exact service_pressure::continuous_cli_recovers_after_ring_backpressure --nocapture
```

This opt-in check uses its own child cgroup and loopback peers. It verifies
80,000 paced observations, waits for the collector child to stop, sends a
16,384-observation burst, then resumes and reconciles the backlog before
another 80,000 paced observations. The last window must not erase previous
loss: the same run ends accounted but incomplete (exit 3), with matching
status and export and no remaining links. In `summary.json`, the 200 ms
window is a setting, not a deadline. `status_intervals_us` measures successive
observed status-file modification times (5 ms polling, first interval
excluded). Polling can miss writes. `collector_rss_kib` samples the CLI's
VmRSS at the first poll and each observed change. This gives two more RSS
samples than retained intervals per running load group. The distribution
is not time-weighted and its maximum is not the process high-water mark.
Neither metric measures the per-event batch latency of
[`--capture-runtime`](script-entrypoints.md#i-want-real-kernel-events-reconstructed-and-replayed).

For sustained pressure **without pausing the CLI**, run the same executable
with a separate output directory:

```bash
sudo env GEWY_SERVICE_PRESSURE_OUT=/tmp/gewy-service-load-new \
  target/release/deps/production_capture_linux_tdd-BUILD_HASH \
  --ignored --exact service_pressure::continuous_cli_recovers_after_sustained_overload --nocapture
```

Between two paced controls (8,000 observations each), 24 consecutive workers
each run 50,000 closed-loop IPv4/IPv6 iterations with no pacing delay. The
4,800,000 observations must reconcile after drain. The test requires actual
user-space budget pressure and checks that neither loss counter increases on
recovery. It does not require a specific kernel loss rate. In `running_load`,
divide `collector_cpu_ticks` by `ticks_per_second` for user plus system CPU
seconds during the offered load, excluding the final drain, peers and test
driver. When normalizing to a million retained observations, use the
settled difference between `drained` and `warm`, not the terminal count
which includes both controls. Work left for the final drain is outside the
timer. Compare actual rates and both loss counters, not just events/s.

To include rendering and publishing the runtime API, use
`--ignored --exact service_pressure::continuous_cli_api_tracks_overload_and_recovery`
with a new directory. This adds one loopback `/health` read per worker to
the load timer. The 24 samples in `running_load.health_matched` must progress
on the same run. The collector commits the status file before updating the API,
so compare their counters **after** drain, not across arbitrary adjacent reads.
The terminal archive must also agree with the final status.

For longer retention checks use the same test binary with
`--ignored --exact service_pressure::continuous_cli_repeated_overload_and_idle`
and a fresh `GEWY_SERVICE_PRESSURE_OUT`. Twelve cycles each add 30 seconds
idle after recovery. This is **one** daemon process and run ID, not twelve
restarts. No allocator trim is requested. Each `summary.json` cycle records
the load, both controls and cumulative snapshots. Subtract `warm` from
`drained` for load-only counters. Idle publication must advance while the
export empties and cumulative counts stay unchanged. Compare like-for-like
idle RSS, anonymous RSS, process high-water mark, threads and descriptors;
resident memory is not a count of live allocations. Check the final export
against status **and** verify detachment separately. These checks use a
200 ms window, a 256 KiB ring and a limit of 4,096 facts, not default sizing.

For the same twelve cycles with the API enabled, use
`--ignored --exact service_pressure::continuous_cli_api_repeated_overload_and_idle`.
Each idle check samples the process before opening the next API connection.
It verifies that the publication generation advanced and the latest API export
has no facts but still carries the recovered cumulative counters.

For at least **one hour under load** on the same API-enabled process, use
`--ignored --exact service_pressure::continuous_cli_api_hour_without_idle`.
Use a new output directory for each build. This opt-in test completes
back-to-back groups of 24 unpaced workers until their cumulative load
timers reach 3,600 seconds. It includes worker launches and health reads,
but not the extra process/status sample between groups. There is no
intentional quiet period, drain or collector restart between groups.
The number of groups varies with worker speed. Compare actual rates, not
raw totals. In the one cycle's `running_load.chunks`, each `checkpoint`
is a running snapshot, not a per-group ledger. Use `drained` minus `warm`
for the whole load, then check the 8,000-observation recovery control,
30-second idle sample, stopped status, archive and exit code.

The driver checks a **240-second deadline per running load group**, not
per worker or per hour. A timeout reports worker progress and the latest
running snapshot. It fails the trial; it is neither a collector exit code
nor proof that the collector stalled. Never substitute those counters for a
terminal report or pool completed groups from an interrupted trial.

To compare builds near the same rates, use
`--ignored --exact service_pressure::continuous_cli_pressure_steps` with a
fresh output directory. Five loads of 800,000 observations target 12k,
16k, 20k, 24k, then 12k observations/s. Each load has its own paced controls.
The worker schedules one pair of IPv4/IPv6 exchanges per tick without
replaying overdue ticks. The reply check is still synchronous, so compare
`expected_observations * 1000 / elapsed_ms`, not just the target. No step
requires loss to occur. Exit 0 is only valid if all steps were lossless.
Use `--ignored --exact service_pressure::continuous_cli_api_pressure_steps`
for the same schedule with the API enabled. Each step includes four
`/health` reads, one per worker, in addition to the settled checks.
For less headroom during a write, run
`--ignored --exact service_pressure::continuous_cli_api_tight_ring_pressure_steps`.
This changes only the test ring from 256 to 128 KiB; the budget is still
4,096 facts every 200 ms. Neither size is the CLI default.

### Publisher Backpressure

To block only analysis, not the entire process, compile the repository's
local test fixture in the isolated guest. Use a private build directory and
fresh absolute output path. As with the other privileged tests, inspect the
local binaries before running them. No external provider is needed.

```bash
rustc --edition=2024 tests/fixtures/external_recovery_engine.rs -o target/release/capture-gate
sudo env GEWY_SERVICE_PRESSURE_ENGINE="$PWD/target/release/capture-gate" \
  GEWY_SERVICE_PRESSURE_OUT="$PWD/target/service-gate-new" \
  target/release/deps/production_capture_linux_tdd-BUILD_HASH \
  --ignored --exact service_pipeline::continuous_cli_bounds_in_flight_publication_and_drains_on_stop --nocapture
```

The fixture holds the first empty analysis while 8,000 paced observations
arrive over at least five 200 ms intervals. There must be no second sealed
window: the reader retains 4,096, charges 3,904 to the user-space limit
and loses none to the 256 KiB ring in this controlled test. On release,
4,000 additional observations must all be retained. Two more runs request
stop before release, checking that the links disappear while the writer is
still blocked. At that point a competing invocation for the same cgroup
must still report `capture_scope_busy` without writing its own status or
export. A normal release publishes the final 4,096 facts and exits 3.
Obstructing the output instead must yield `output_write_failed`, failed
status and exit 1, with the same capture accounting. Once that process
exits and the obstruction is removed, the test reuses the cgroup, port and
output paths. It waits for a **different** running `run_id` starting at
zero, then verifies a clean stop with 64 newly retained observations.

Two additional cases use a three-second window with **64 observations
already in the blocked publication**. They add another 8,000 while it is
held. In `read_first`, the test releases the gate, reads the running
export (IDs 1 through 64), then requests stop. In `stop_pending`, it
requests stop before release and checks that the scope is still owned.
It does not sample the first file in that case. Both terminal exports must
contain IDs 65 through 4,160 exactly once each, even if timestamp order
differs from ID order. Both terminal statuses must account for **4,160**
retained and 3,904 discarded. A terminal file contains only the last
window, not all retained observations from the run.

The [terminal samples](../project/status/evidence/gewyvern_publication_20261229.json)
also drive an [offline reader check](development.md#replay-publication-changes-in-one-hub-window).
The separate `nonempty_handoff` trials are not extra reader samples.
These checks do not promise that an indefinitely blocked filesystem will
return in bounded time.

### Installed Publisher Replay

The pressure and publisher-backpressure tests above default to the build
tree. To check the **installed** product, use a clean, isolated Linux guest
with only loopback, the matching kernel tools and the matching release's
protocol files. Install one package normally and check package ownership of
`/usr/bin/gewyvern`. Use a test runner built against the same product version.

Add `GEWY_SERVICE_INSTALLED_SHA256=...` to each test's environment. Supply
the 64 lowercase hex digits for **the CLI bytes from the independently
verified package**, not the archive digest or a digest computed solely from
the installed executable. An empty value is an error, not a request for the
workspace build. The [runner](../tests/production_capture_linux_tdd/product.rs)
checks the CLI and the installed `dns/udp` manifest and source, resolves the
entry under `/usr/share/gewyvern/protocols`, and rechecks before each child
and before writing the summary. The product receipt is not proof of a
successful run. Require a successful test **and** its final summary.

Use one fresh private parent directory per package. Set
`GEWY_SERVICE_PRESSURE_OUT` to the corresponding absolute child path below
for each test. The runner creates each child. Run the tests separately,
using the compiled [local gate](#publisher-backpressure) only for the last one.

| Child | Exact ignored test |
| --- | --- |
| `sustained` | `service_pressure::continuous_cli_api_tracks_overload_and_recovery` |
| `forced_ring` | `service_pressure::continuous_cli_recovers_after_ring_backpressure` |
| `pipeline` | `service_pipeline::continuous_cli_bounds_in_flight_publication_and_drains_on_stop` |

Keep just `product.json` and `summary.json` in each of those three
subdirectories for [private reader replay](development.md#replay-publication-changes-in-one-hub-window).
These contain real run IDs, scope paths and ports. Do not publish them as
examples. Matching receipts are a consistency check, not authentication of
the live producer. A workspace trial must not stand in for an installed one.

### Continuous Catalog Restart

Use the same isolated release test executable as [above](#continuous-cli-pressure)
and a fresh directory. The test changes a DNS alias in a private registry
while the collector runs, reads the loopback API before and after the edit,
then restarts against that same registry. Both terminal catalogs must match
their respective running views. No installed package is edited.

```bash
sudo env GEWY_SERVICE_CATALOG_OUT=/tmp/gewy-service-catalog-new \
  target/release/deps/production_capture_linux_tdd-BUILD_HASH \
  --ignored --exact service_catalog::continuous_cli_pins_catalog_until_restart --nocapture
```

### Unsupported Kernel Check

This **negative** test is only for an isolated guest known to reject
`bpf_get_netns_cookie` for `cgroup_skb`, with the compiler, libbpf and other
prerequisites installed. It does not replace the positive lifecycle test.
The observed rejection on `6.12.117+deb13-cloud-arm64` is not a claim
about every build of Linux 6.12. The test parses all of stderr, checks
the error classification and verifies no publication or attachment remains.

```bash
sudo env GEWY_UNSUPPORTED_CAPTURE_OUT=/tmp/gewy-unsupported-new \
  target/release/deps/production_capture_linux_tdd-BUILD_HASH \
  --ignored --exact unsupported_kernel_returns_one_capture_error_without_attaching --nocapture
```

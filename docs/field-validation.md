# Field Validation

This note defines the practical field-validation phase for the active
`2.10.x` line.

Use the [protocol capability map](protocol-capability-map.md) to distinguish
formal CLI observations from validation-only peer results and registry entries.

The goal is simple:

- stop judging readiness only from architecture and contract cleanup
- start judging readiness from repeated real-world operator use
- define which outputs must stay stable enough under that use

## Post-Split Handoff

The [Leselang product cleanup boundary](leselang-repository-handoff.md#product-cleanup-closeout)
is closed. Retained legacy API facades, product adapters and the independent
language's future full-VM work do not block Gewyvern capability field testing.
The runtime dependency gate keeps Gewyvern itself independent of the control
stack; its development-only integration tests are a separate concern.

For the current operating scope, see the [release notes](history/v2.10.x.md).
The [history recovery results](production-udp-offload-service.md#changing-retention-between-evictions)
cover a single writer interrupted during eviction. [Two real collectors](field-findings.md#two-collectors-commit-in-reverse-timestamp-order)
also cover a late terminal under a different retention policy. [Six same-host
interruptions](field-findings.md#interrupted-late-terminal-on-either-side-of-the-index-switch)
cover both sides of that index switch. [Six double-crash trials](field-findings.md#a-second-crash-during-late-terminal-recovery)
separately cover interruption of reclamation and partial eviction during
recovery. The [expired-writer check](field-findings.md#only-expired-terminals-arrive-after-recovery)
verifies cleanup without any newer terminal commit. Power loss and
independent-host qualification remain open.

## Same-Commit Package Check

On 2026-12-12 the [CI #108 package comparison](live-mdns.md#package-comparison)
paired fresh Ubuntu DEB and Fedora RPM install checks with five isolated
Avahi observations per extracted CLI and a same-host workspace control.
All 15 collectors exited cleanly. The two containers did not supply two
independent kernels. This is neither an installed-service test nor evidence
of a public release.

The [DNS comparison](live-dns-tcp.md#package-comparison) used those same
verified CLI payloads, not another installation. Two full runs compared the
workspace, DEB and RPM with the same isolated CoreDNS configuration. Each
product passed six UDP/TCP controls, four DNS error controls and seven TCP
reuse cases. Nine intentionally partial captures per run correctly exited 3.

The [SNMP comparison](live-snmp.md) repeated seven cases per product with
separate full and summary-only runs. Original CI #108 packages and the
workspace agreed on the existing fields. Only the updated workspace has
the new response counters. Do not distribute raw SNMP packet exports.

The [HTTP/1.1 package comparison](live-http-status.md#package-comparison)
repeated 13 client connections per product on private loopback. Two full
runs agreed. Caddy served the real responses; a separate controlled peer
exercised EOF and reset around the 13-byte status boundary.

## Repeat The TCP Peers

For a comparable baseline, use the same checkout on both physical Linux hosts.
Build as an ordinary user on each host:

```sh
cargo test --locked --profile lean -p gewyvern --test production_capture_linux_tdd --no-run
```

On an authorized isolated lab host with cgroup v2 and BPF, use the **exact test
executable path** printed by Cargo, not a wildcard over old binaries. Keep the
build paths available: the tests run the CLI built by Cargo and use peer fixtures
from the checkout. The ten base cases need Caddy, Node, Redis, PostgreSQL
(16 by default), dig, bpftool, and the pinned local CoreDNS, Memcached, MySQL, Mosquitto, NATS and Mailpit
images used by the individual tests. Do not enable network image pulls or change
sudo policy for this check.

```sh
# Set TEST_EXE to the executable Cargo printed and RUN_DIR to a new absolute
# directory under a trusted private parent.
sudo GEWY_TCP_CAMPAIGN_OUT="${RUN_DIR:?set RUN_DIR}" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact tcp_campaign::real_peers --nocapture
```

The parent directory must exist and be trusted; the run directory **must not
exist**. The runner executes the base tests serially, including their
own client assertions and cleanup checks. Only a successful full run publishes
`summary.json`: kernel, architecture, hashed machine ID, CLI and harness
SHA-256, exact passing tests and one representative real-peer report hash per
CLI. Case directories retain the other raw reports. On failure, inspect the
private per-command log and repeat in a **new** directory. Do not share the raw
logs or use a missing summary as a pass.

This is one host's evidence, not a certification or the entire per-protocol
suite. Compare report semantics rather than expecting identical hashes across
runs (ports and socket identities vary). Confirm physical hosts independently
and require different kernel releases: an SSH alias, a VM, a container or a
machine-ID hash by itself does not establish physical independence.

**Managed Linux preflight (2026-12-07).** On `gewyvern-linux` at `65e2ca3d`
(Linux 6.18.64), the [HTTP/2 preflight and peer control](fixtures/gewyvern_http2_cloud_preflight_20261207.json)
found the cgroup v2 mount read-only to the test process, despite a writable
underlying superblock. The scoped test and capture CLI were **not started**;
there is no CLI exit code or report. Node on PATH completed two streams on
one loopback connection (IDs 1 and 3, HTTP 200 and 201). This verifies the
peers, not BPF attachment or collection on this kernel. Use this environment
for unprivileged regressions and retain the independent-host capture gate.

**Separate December 30 trial:** [Ubuntu and Codex Cloud](leserpent-2-roadmap.md#ubuntu-and-codex-cloud)
ran independent daemons and real DNS collectors in **guest** kernels.
This did not attach a collector to the managed Cloud kernel or repeat the
TCP campaign. Keep that distinction when reporting host coverage.

Use the following layers to repeat or extend a campaign. A harness check is
not evidence for the formal CLI unless that check actually runs the product.

1. Establish the server/kernel/toolchain and packaged-binary identity, then verify standalone CLI, service startup, stop and restart behavior.
2. Cross-check high-frequency and mixed protocol evidence through `registry`, `high-frequency` and `debugger-cross`, including negative cases that must not overclaim.
3. Exercise `runtime-operator` and `runtime-lifecycle` for malformed input, recovery and continued service readability. `resilience-roundtrip` only prepares helpers/configuration/runbook files; do not count it as executed fault injection.
4. On the authorized Linux lab, run real attach/kprobe/TC checks and the owned target-container scenario. Use a dedicated TC test interface and leave unrelated services, containers and traffic-control rules intact.
5. Run `linux-tcp-capture` on the host to correlate owned loopback socket cookies with real kernel TCP states, reconstruct sessions and replay exports. Add `--juice-shop` for owned private-container HTTP 403/500 request-to-flow correlation and an unselected HTTP 200 negative control. Use the mutually exclusive `--http-boundaries` mode for a real split response and misleading status text in a normal response body. Keep client I/O, raw BPF facts, packet-local DSL candidates and SYN-ACK-anchored derived prefixes separate. These bounded fixtures do not prove general stream reassembly, vulnerability detection or arbitrary process capture.
6. Run the mutually exclusive `linux-tcp-capture --capture-recovery` mode for actual map-write loss, packet/TCP event limits, an unreported snapshot gap, and owned child error/abort/SIGKILL recovery. Keep rejected captures invalid and verify both link detachment and identity-scoped cleanup before fresh capture. This is bounded fault injection, not sustained-load acceptance or supervisor/host crash recovery.
7. Use `linux-tcp-capture --capture-load` for a bounded baseline/capture/capture/baseline pressure comparison: four sixty-second phases, cgroup CPU and memory, application RTT, explicit capacity rejection, and a fresh post-pressure capture. The 128-slot snapshot control saturates during warmup; this measures the discard path, not continuous capture delivery.
8. Use `linux-tcp-capture --capture-stream` for the bounded 1-MiB ring-to-Rust path: baseline, continuous consumption, paused-consumer overflow/resume, repeated consumption and final baseline. Preserve counter reconciliation, per-phase completeness and actual kernel-to-sink latency. A successful fault campaign does not turn the intentionally lossy phase into complete evidence. Full runtime-ledger ingest, durable storage, arbitrary-network loss and open-loop tails remain separate acceptance work.
9. Use `linux-tcp-capture --capture-runtime` to add actual runtime ingestion and analysis in independent, bounded 256-fact sessions. Reconcile analyzed facts with deliveries, verify representative JSON samples through fresh-session reanalysis, and preserve explicit incompleteness under a slow consumer. Batch completion latency is distinct from sink acceptance; cross-batch session state, full-stream exports and durability are not covered.
10. Use `linux-tcp-capture --capture-mixed` for variable payloads, split/coalesced writes, half-close completion, fresh socket identities and a same-endpoint unselected neighbor. Check contiguous TCP byte ranges and actual prefixes independently of application message counts. Reject gaps/retransmission/overlap rather than claiming generalized reassembly; keep full-byte application checks separate from prefix-only capture. This is a finite correctness campaign, not a throughput or vulnerability-detection claim.
11. Use `linux-tcp-capture --auth-breadth` to connect real FTP control and LDAP simple-bind targets to the same kernel evidence path. For each protocol, compare selected success/denial with an unselected denied neighbor, reconstruct only complete bounded server bytes, and run the existing protocol packages with JSON replay. Unsupported process/route probes remain explicitly unavailable. This does not certify the whole protocol catalog, TLS decryption, request-side payloads, FTP data transfer or LDAP search/modify/SASL.

12. Use `linux-udp-capture` for private CoreDNS queries with two owned IPv4 UDP sockets: success, FORMERR/SERVFAIL/NXDOMAIN/REFUSED, a truncated reply, a dropped reply with bounded timeout and subsequent recovery. Reconcile both captured directions byte-for-byte against native client I/O, exclude a same-target neighbor, and replay packet-only DNS packages. Shared DNS transaction IDs must not merge socket identities. TC is not successful resolution, timeout is not a DNS error code, and transport phases are not full DNS parsing.
13. Use `linux-tcp-capture --data-breadth` for private PostgreSQL/Redis targets: authentication refusal, successful queries/reads, query/command errors, same-connection recovery, missing keys and error-looking normal values. Schema 2 adds explicit transaction failure/rollback, NULL versus empty text, binary Redis values and pipelined replies. Compare complete SYN-ACK-anchored server streams with bounded native client I/O and replay six existing packages, excluding same-target neighbors. Seven-byte client reads are not a claim of forced TCP segmentation. The finite 1024-byte prefix does not change the 64-byte streaming ABI. PostgreSQL error candidates use a conservative English field layout, not a full decoder; authentication-message/ReadyForQuery/bulk stages alone do not prove login/query/key success.

14. Use `linux-tcp-capture --mysql-memcached` for private MySQL 8 native-password and Memcached binary targets. Check MySQL login refusal versus query syntax errors, NULL versus empty rows and same-connection recovery. Check Memcached missing keys, APPEND `NOT_STORED`, oversized SET rejection, unknown commands, empty/binary values and successful reads after errors. Validate every matched packet's status, not only aggregate socket membership; replay seven existing packages and exclude same-target neighbors. The runner requires preloaded digest-pinned images and removes its own targets and networks.

15. Use `linux-tcp-capture --messaging-breadth` for real Mosquitto/NATS targets. MQTT checks identifier refusal, a seeded persistent-session resume, QoS 1/2 acknowledgements with exact IDs, resumed subscription delivery and ping. NATS checks authentication denial, permission-error recovery on the same connection, and empty/binary/control-looking message bodies. Reconcile complete server bytes, replay nine packages and exclude same-target neighbors. The seed is setup, not captured evidence; in-memory session resume is not crash durability. Message acknowledgements do not prove downstream persistence.
16. Use `linux-tcp-capture --smtp-breadth` for a separate real Mailpit mail-submission target. Check multiline replies, auth and recipient refusal, command-order errors and two accepted DATA transactions after recovery. Reconcile complete server bytes and all emitted receive-stage candidates; NOOP/RSET and recipient errors must not become message outcomes. Eight packages are replayed, with negative-only real coverage for post-body denial. No TLS, mailbox content, external delivery or crash-durability claim.
17. Use `linux-tcp-capture --pop3-breadth` for a fresh real Mailpit mailbox retrieval target. Seed through uncaptured native SMTP, then check password/unauthorized errors, LIST/UIDL/RETR, dot-stuffing and DELE/RSET recovery. Reconcile all raw bytes and replay three packages without classifying bare `+OK` or generic `-ERR`. Report the pinned server's extra RETR CRLF explicitly, not as conformant octet counts. No TLS, APOP/SASL, general dialogue correlation or deletion-durability claim.
18. Use `linux-tcp-capture --rtsp-breadth` for isolated MediaMTX RTSP/1.0 control. A native publisher supplies private SDP before capture. Verify missing-path 404/EOF then a fresh successful connection, UDP SETUP refusal followed by TCP SETUP, PLAY/keepalive/PAUSE/resume/TEARDOWN, exact CSeq/session identities and server-byte reconciliation. Replay four packages and packet-check every emitted receive stage. Complete headers are bounded to 512 bytes in product predicates; this is not TLS/authentication, RTSP/2.0, general stream reconstruction or RTP quality evidence.
19. Use `linux-udp-capture --snmp-breadth` for read-only Net-SNMP GET/GETNEXT/GETBULK, noSuchObject, wrong-community timeout/recovery and same-ID socket isolation. Reconcile all kernel bytes before replaying three packages, reproduce fixed-PDU-offset misses on the same capture, and check cleanup plus a fresh HTTP capture. Bounded complete BER candidates are not authorization, successful-value, full-walk or transaction-correlation proof; v3 and notifications remain outside this slice.
20. Use `linux-udp-capture --ntp-breadth` for isolated chrony local-reference and unsynchronised targets. Disable clock control with both `-x` and absent `SYS_TIME`, and configure no external time sources. Verify v3/v4, exact originate echoes, short-datagram timeout/recovery, separate sockets sharing an origin, packet-only replay and post-cleanup HTTP. Store 64-bit timestamp fields as fixed-width hex strings. Usable header fields do not prove accurate time, clock discipline, NTS authentication or product request correlation; a missing qualified reply is not proof that no UDP response arrived.

21. Use `linux-udp-capture --stun-breadth` for private coturn Binding only. Check the transaction echo and XOR-mapped local address independently, error 420 with its UNKNOWN-ATTRIBUTES list, optional attribute padding, short-packet timeout/recovery, same-transaction sockets, excluded neighbors and two packet-only package replays. Reproduce the old two-byte request false positive on the same capture. The fixture disables TURN relay and publishes no ports; this is not public NAT, ICE, authentication, FINGERPRINT verification or TURN allocate/refresh coverage.

22. Use `linux-udp-capture --ipv6-dns` to run the existing CoreDNS A-query cases over a per-run IPv6-only ULA /64. Compare all 128 source/destination bits and preserve IPv6 EtherType plus full IP packet length through runtime export/replay. Verify four DNS errors, TC, bounded timeout/recovery, same-ID sockets and an excluded neighbor without IPv4 fallback. No manual host/daemon configuration changes are required; Docker manages the temporary network. Direct UDP after the base IPv6 header is the bounded acceptance surface; extension headers, fragments, jumbograms, checksum verification and AAAA questions remain unproven, as does absence of pre-hook kernel reassembly. Re-run IPv4 DNS, SNMP, NTP and STUN when changing the shared collector.

23. Follow fresh IPv6 DNS capture with the ignored `ipv6_capture_ingest_tdd` test, using the environment and commands in [ingest modes](ingest-modes.md). Send the actual captured facts to separate product CLI processes over Unix, IPv4 TCP and IPv6 TCP for both unchanged DNS packages. Require the default fragment plan, identical accepted facts and phase evidence, advisory trust, malformed-input recovery and export/replay. This closes the external-fact input path, not automatic production eBPF attachment or continuous collection; IPv6 TCP ingest is not IPv6 TCP packet capture.

24. Run the named ignored `production_capture_linux_tdd` lifecycle test using [live UDP capture](live-udp-capture.md). This starts the formal product CLI/`--serve` producer, not the validation collector. Require real IPv4/IPv6 packet facts, sustained API publication, exact final accounting for deliberate kernel/user loss, duplicate-scope rejection, graceful stop, SIGKILL detachment, output-failure cleanup, scope-removal rejection and fresh-run recovery. Keep the bounded loopback duration and kernel version explicit; do not infer TCP, persistent transactions, automatic installed-service selection or hour-scale production performance.

25. Run `installed::installed_capture_service_tls_lifecycle` from the same ignored Linux test binary using [installed UDP service](installed-udp-service.md). Install an explicit capture plan through the native request, then launch the actual copied generation executable. Require private runtime roots, immutable plan binding, pinned-CA TLS, token rejection, real dual-stack exports/replay, startup/output-failure detachment, fresh restart and loss exit code 3. Keep `test` profile/process-level evidence separate from systemd activation, supervisor restart, reboot and Leserpent deployment UI selection.

26. Run `installed::systemd::generated_unit_restart_and_failure_recovery` using [systemd UDP recovery](systemd-udp-recovery.md) on a real host manager. Execute unchanged generated units only from unique `/run` names, never enable them, and retain manager references for accurate exit metadata. Require real TLS packet exports, SIGKILL automatic restart, TLS/output/cgroup repair without manual restart, persistent-failure rate limiting plus explicit operator reset, exit-3 non-restart and owned cleanup. Keep native installer activation, boot enablement and reboot outside this proof.

27. Use `linux-udp-capture --production-dns` and `--production-ipv6-dns` for the [formal CLI against real CoreDNS](production-dns-field.md). Reuse the private target/client fixtures, but let the actual product process own BPF attachment and analyze both DNS packages. Require exact socket/direction/full-bounded-payload multisets, all observed replies, four RCODEs, TC, timeout/reuse, an outside-cgroup neighbor, truthful final loss counters, replay and complete cleanup. Do not substitute validation capture or infer cross-window correlation, full DNS parsing or throughput.
28. Use `--production-snmp`, `--production-ntp` and `--production-stun` for [formal CLI management UDP checks](production-management-udp-field.md). Require per-package real target traffic, exact bounded bytes, phase provenance including negative outcomes, outside-cgroup neighbor exclusion, final accounting and detach/replay. NTP must retain both unsynchronised and local-reference configurations with host clock control disabled; coturn remains STUN-only. These IPv4 runs do not imply authentication, transaction correlation, clock discipline, NAT traversal or throughput.

29. Run the [HTTP/1.1 status observer](live-http-status.md) against split
responses and real Caddy on IPv4 loopback. Check an outside-cgroup neighbor,
a body starting with status-like text, a pre-attach connection and socket
capacity. This is a formal CLI prefix report, **not** a TCP protocol-package
export or a general live TCP producer.

30. Run the [Redis RESP2 observer](live-redis-resp.md) against a disposable
real Redis server. Compare the actual wire replies with the ordered CLI types
and lengths; require correct bulk/error boundaries, binary and empty/null
distinctions and scope exclusion. A mixed EXEC must count only actual error
frames inside its two-level result. Use a separate writer to trigger WATCH
and distinguish null-array cancellation, an empty EXEC and top-level
EXECABORT. Require explicit incomplete reports for overflow, three array
levels and a connection established before attachment.

31. Run the [PostgreSQL backend observer](live-postgres.md) against a private
SCRAM-authenticated cluster. Require an independent psql denial and simple-query
oracle, idle/active/failed readiness, rollback recovery, and large row contents
that resemble errors but emit no error event. For integrity errors, compare
each bucket with psql's `:SQLSTATE`; include an immediate and a deferred
foreign key failure, a neighboring unlisted code and a NOTICE carrying a known
error code. Verify a subsequent read on the same connection. Require explicit incompleteness
for unsupported COPY and event overflow. Run the Redis observer as a regression
when changing their shared socket tracking.

32. Run the [Memcached binary observer](live-memcached.md) in an offline
network namespace. Compare positive, negative and quiet replies to the
client's opaque IDs and byte-exact values; do not count quiet requests as
responses. Record the real server separately from controlled peers which
force split headers, partial bodies and inconsistent GET flags.
For arithmetic, check creation, increment, decrement to zero, missing and
non-numeric keys against the client's independent result. The observer must
not expose any numeric counter payload or mistake it for a new frame.
For quiet arithmetic, pipeline more successful operations than the reply
limit, check the actual errors by opaque ID up to a NOOP, then independently
read the final value. Only observed replies may consume event slots.
For quiet writes and deletes, exercise SETQ with an oversized item, ADDQ on
an existing key, and both REPLACEQ and DELETEQ on a missing key. Require all
four error frames with their original opcodes, then a NOOP, a GET hit and a
GET miss on the same socket. Verify the GET bytes independently.
For quiet append/prepend, verify the reversed order of successive prefixes and
the insertion order of suffixes around a binary value. Compare missing-key
and stale-CAS errors; neither may modify the value or disrupt subsequent reads.
For GETK/GETKQ, verify the echoed key and value on the client, including an
empty hit and a maximum-size Memcached key. Require separate lengths only on
keyed hits, no event for silent misses and no raw key/value in reports. Check
that a NOOP and ordinary GETs still parse after the keyed replies.
For TOUCH/GAT/GATQ, renew three items with the same original deadline as an
untouched control. Read all four between deadlines (only the control must
miss); after the new deadline all three renewed items must miss while a
non-expiring item still hits. Follow a batch of silent GATQ misses with a
GATQ hit and NOOP on the same socket. Use client reads, not capture statuses,
as proof of expiry.
For FLUSH and FLUSHQ, use only a newly created private Memcached instance.
Seed non-expiring keys; confirm they hit before an immediate flush and miss
on the next reads. For delayed flush, read an existing key and write/read a
second one during the delay; both must miss afterwards, while a newly written
value still hits. Fence both commands with NOOP on the same socket and compare
the ordered replies by opaque ID. A silent flush is never an inferred event.
For VERSION and STAT, pipeline an empty series, default stats and settings on
a fresh private daemon. Count each named frame and verify each empty terminator
and opaque ID on the client; compare only the counts with the observer. Follow
with VERSION, a rejected STAT and ordinary replies on the same socket. Check
that missing terminators and mismatched IDs never produce successful summaries.
For QUIT and QUITQ, verify orderly EOF on the client. Compare an acknowledged
NOOP followed by each operation with a fresh socket that sends only QUITQ.
The last socket must have zero observed replies; EOF alone cannot identify a
command. Use a controlled peer, not a daemon close, to check truncated replies.

33. Run the [MySQL classic observer](live-mysql.md) with a private MySQL 8
instance. Require the same errno/SQLSTATE pair in both login and command
phases, NULL versus empty, all three supported row-length encodings, and
recovery on the original socket. Keep real-server runs separate from
controlled splits, malformed framing and a missing result terminator.

34. Run the [MQTT broker observer](live-mqtt.md) against a private Mosquitto.
Queue a binary QoS 2 message for a disconnected subscriber; disconnect again
before PUBREC and check the redelivery's packet identifier, DUP and exact body
against the independent client. Compare broker acknowledgements on the
publisher and subscriber sockets separately. Keep controlled frame-boundary
tests distinct from the real broker.

35. Repeat with [Mosquitto disk persistence](live-mqtt.md) and cleanly stop
the broker between steps. Require an offline queue to survive, a QoS 2
PUBLISH without PUBREC to return with DUP and its original identifier, and
an outstanding PUBREL without PUBCOMP to resume without another PUBLISH.
Restart once more after completion and compare with an independent empty
database. Record the on-disk checkpoint chain separately from CLI events.

36. Repeat the [MQTT crash fixture](live-mqtt.md) with periodic saves off.
Compare the same acknowledged offline publications with and without a forced
checkpoint before SIGKILL. Kill again after an unsaved PUBCOMP and ping:
the previous checkpoint must replay PUBREL, not the payload. Confirm that
saving the repeated completion removes that replay. Retain database and
report hashes; do not generalize process-kill evidence to power loss.

37. Interrupt the [MQTT checkpoint writer](live-mqtt.md) halfway through
writing the temporary database and after close but before replacement. Give
the old generation one inflight and one queued message (A/B), and the new
generation different messages (B/C). Require A/B on original-directory
recovery and B/C from a copy of the complete candidate. Compare client bytes
and CLI frame metadata independently. After recovery, require no temporary
files after either of two successive saves and no replay after the queue drains.

38. Run the [HTTP/2 server-frame observer](live-http2.md) on a real plaintext
connection with two concurrent streams. Compare one reset, one completed
response and a separate GOAWAY with the client's observations. Use separate
wire fixtures for byte splitting, truncated GOAWAY and unsupported/over-limit
connections; never infer HTTP status from END_STREAM.
Repeat with `--client-resets`, swapping the initiator of CANCEL. Only the
sending direction may report RST_STREAM. A reset-shaped DATA payload must
not create an event; bad client framing must not erase valid server evidence.
Force a [multi-frame header block](fixtures/gewyvern_http2_continuation_linux_x86_64_20261203.json)
in each direction. Verify the field at each receiver but export only the block
count and stream outcome. Require a missing final fragment to withhold END_STREAM.
Enable [DATA and HEADERS padding](live-http2.md) on both real peers. Verify
binary upload and response bytes at the receivers and require nonzero padded
frame counts in both directions. Test impossible lengths and missing final
padding separately; neither should produce a trusted event or count.
Repeat with a priority-bearing request, first as generated by the client library,
then with padding and CONTINUATION on the same field block. Require one
priority HEADERS in each run, not an extra event for the continuation or
a count for a standalone PRIORITY frame.
Have the server promise two streams on one request, reject the first from the
client before any pushed response, and completely read the second. Compare the
parent and promised IDs and the independent parent/child bodies. An incomplete
promise, or a CONTINUATION on the promised ID instead of the parent, must not
produce a reservation or a stream end.
Run again with `--push-settings`: have the client await each ACK while disabling
and re-enabling push, with an unrelated SETTINGS round in between. Compare both
peers' observed settings with the [CLI qualification](fixtures/gewyvern_http2_push_settings_linux_x86_64_20261203.json).
Check promises on either side of a disable ACK using separate controlled frames.
For [HTTP/2 flow control](fixtures/gewyvern_http2_window_linux_x86_64_20261203.json),
compare per-direction connection and stream credit with live peer observations.
Use a PING barrier at zero stream credit, not a timed pause, to separate
connection-only credit from the stream increments needed to finish the body.
For [DATA accounting](fixtures/gewyvern_http2_data_linux_x86_64_20261203.json),
compare each receiver's application length and flow-controlled length with
the CLI totals in the sender's direction. Include padding-only DATA, a zero
pad length and an unpadded empty frame; do not infer a remaining window.
For [multiplexed flow control](fixtures/gewyvern_http2_multistream_linux_x86_64_20261203.json),
run the same two-stream transfer in aggregate mode and with `--stream-flow`.
Check the sender's window at a PING barrier, let the sibling finish, then grant
only the exhausted stream more credit. Compare each direction's wire order
with its peer oracle, not a synthetic timeline across both directions.
For the [connection-window case](fixtures/gewyvern_http2_connection_window_linux_x86_64_20261203.json),
drain the connection with DATA on two streams, without automatic receive-credit
updates. Record each raw stream window as well as the effective send window.
After a stream-only grant, require a positive-length send on each stream to
fail locally. Only then signal the receiver to grant connection credit. Require
the resulting two DATA lengths to sum to that single grant, not to twice it.
For [dynamic initial-window changes](fixtures/gewyvern_http2_initial_window_linux_x86_64_20261203.json),
shrink only after receiving DATA on an active stream. Verify unchanged
connection credit, a negative stream window, and progress on the other open
stream. Test a positive-length write at negative, zero and positive credit.
Compare SETTINGS advertisements separately from stream grants; neither is
evidence of a local send failure without a sender-side check.
For [SETTINGS-only recovery](fixtures/gewyvern_http2_settings_regrow_linux_x86_64_20261203.json),
forbid WINDOW_UPDATE in both directions. Spend different amounts on two old
streams, then open a third after the sender confirms the first increase.
Compare its full starting credit with the old streams' remaining credit and
check the next adjustment on all three. Confirm zero vs. positive credit by
attempting nonempty DATA, not by timing a pause.
For the [half-closed POST](fixtures/gewyvern_http2_halfclose_linux_x86_64_20261203.json),
send an early response while the request body is still open. With the upload
window negative, grow only the response window. On receipt of its END_STREAM,
try a one-byte upload before signalling the server to grant stream credit.
Require a local refusal, then success after the grant, with both peers verifying
the actual bodies. The CLI should show the grant after the final response DATA
on the server side and the final request DATA on the client side.
For the [reverse case](fixtures/gewyvern_http2_request_end_linux_x86_64_20261203.json),
spend the whole response window before completing the request. Have the server
try a one-byte write both before and after receiving request END_STREAM and
record its connection credit at both refusals. Only then signal the client to
issue a stream-only grant. Require final response DATA of exactly that size
and no connection grant; local refusals are peer evidence, not CLI events.
For the [empty DATA case](fixtures/gewyvern_http2_empty_end_linux_x86_64_20261203.json),
let the client confirm receipt of the entire window without refunding credit.
Require the sender to try one byte, then send unpadded empty DATA with END_STREAM
at zero credit. Compare each DATA length, flow-controlled length and end flag
with the receiver. A post-end PING/ACK distinguishes stream completion from
socket closure. Check frame count separately from total bytes; no grant or
second end event should appear.
For the [padding-only credit boundary](fixtures/gewyvern_http2_pad_credit_linux_x86_64_20261203.json),
start stream 1 at zero credit. Compare Pad Length 0 at windows 0 and 1,
then Pad Length 255 at windows 255 and 256. Have the sender signal each
refusal before the client grants the missing byte. Check that the peer and
CLI agree on two DATA frames, zero body bytes and 257 flow-controlled bytes;
the final grant is stream-only, and only the second DATA ends the response.
For the [connection-credit counterpart](fixtures/gewyvern_http2_pad_conn_linux_x86_64_20261203.json),
keep stream credit above 256 and leave connection credit at 255. Attempt the
same final padded DATA before and after a stream-only grant. Require both
attempts to fail without spending credit, then grant one connection byte.
Compare raw connection and stream balances with the sender's effective window;
the receiver must complete on that final DATA and still receive a PING ACK.
For the [TCP sequence diagnostic](fixtures/gewyvern_http2_sequence_context_linux_x86_64_20261203.json),
keep natural and deliberately duplicated traffic in separate runs. Correlate
the first failure with a header-only trace of the same socket and direction,
not with the application outcome alone. A controlled duplicate must leave the
application response intact but the capture incomplete, with no frame events.
Do not count it as a pass of the ordinary complete-capture baseline.
For the [positive-offset counterpart](fixtures/gewyvern_http2_forward_gap_linux_x86_64_20261203.json),
compare identical HTTP/2 requests with and without delaying just the first
response DATA write. Match the reported delta and rejected segment length to
the two independently serialized frame sizes, including headers. Check the
marked queue's packet and drop counts, complete delivery to the client, and
an intact request-direction event list and byte count in both reports.
For [connection isolation](fixtures/gewyvern_http2_socket_isolation_linux_x86_64_20261203.json),
keep two POSTs open on the same server port and stream ID, then delay only
one response. Reverse socket creation order in a fresh run. Match rows to
the clients' Linux SO_COOKIE and local port; compare request lengths to the
server and response frames to each client. Require exactly one incomplete
direction, two completed application exchanges and an incomplete global report.
For [sequential tuple reuse](fixtures/gewyvern_http2_tuple_reuse_linux_x86_64_20261203.json),
keep the listener and collector running, let the server close the first TCP
connection gracefully, then bind the new client socket to the original port.
Fail rather than falling back to a different port. Have both peers record
their endpoints and the client read both socket cookies. Repeat with the gap
first and last. Use the server-observed request path to match its independent
measurements: the port no longer distinguishes the two accepted sockets.
For [abortive reuse](fixtures/gewyvern_http2_abort_reuse_linux_x86_64_20261203.json),
reset the first accepted socket only after the client confirms the cut point:
between complete frames, or after a full terminal DATA header but only three
of its twelve payload octets. Require ECONNRESET rather than EOF and no
completed stream at the client. Compare the two CLI outcomes, the intact
request, and the new socket's completed response and post-response PING ACK.

### Breadth Acceptance

The [private MTU-1500 network check](production-udp-network.md) adds two actual
network namespaces, veth interface identity and kernel-fragmented IPv4/IPv6
traffic through the formal CLI. Require separate run-local namespace identities,
actual fragmentation/reassembly counter deltas, exact per-socket bounded facts,
replay and cleanup. Do not infer raw-fragment capture, product-owned reassembly,
physical-network coverage or persistent namespace identities.
The [selected-port loss variant](production-udp-network.md#network-loss-and-recovery)
adds actual request/reply drops and same-socket recovery. Require independent TC
hit/drop counts and exact per-endpoint packet facts; application timeouts must
not be confused with collector loss or treated as proof of a specific root cause.
The [bounded netem variant](production-udp-network.md#delay-duplication-and-reordering)
adds actual delay, request/response copies and inverted receive sequences. Require
full multiplicity, exact per-socket directional order, live selected-port queue
settings/counters and same-socket recovery; do not infer global wire ordering.
The [native error/recovery variant](production-udp-network.md#send-errors-and-socket-recovery)
adds local `EMSGSIZE`, remote `ECONNREFUSED`, actual ICMP error-queue entries,
unchanged client sockets and distinct server socket generations. Require no
invented local sends or server receives, exact native error metadata and clean
recovery; do not confuse the independent oracle with product ICMP analysis or
routed PMTU support.
The [receive-pressure variant](production-udp-receive-pressure.md) adds actual
application truncation and receive-queue exhaustion. Require exact read/send
counter deltas, observed partial bytes and flags, native queue drops reconciled
with delivered IDs, a matching recovery `SO_RXQ_OVFL` count, and independent
packet facts. Never equate cgroup ingress with a successful application read.
The [GSO/GRO boundary variant](production-udp-offload.md) requires native
segmentation and actual GRO ancillary metadata. It verifies production UDP L4
normalization at 4/16 segments, explicit 17-segment rejection, short tails,
ordinary recovery and unselected-port exclusion. A paused-reader/4 KiB ring case
must discard received partial groups, reconcile loss and resume correctly.
Do not extend this single-host veth proof to tunnels or physical NIC offloads.
The [offload service variant](production-udp-offload-service.md) forces a real
group across consume/publication boundaries. Check whole-group reservation or
refusal, no tail resurrection after freeing capacity, cumulative counters and
fresh `run_id` after SIGKILL, rather than assuming a `running` file proves recovery.
Its [idle-expiry variant](production-udp-offload-service.md#idle-expiry-and-capacity-recovery)
keeps a real partial group across empty windows, verifies timeout without new
traffic or shutdown, and requires capacity recovery without erasing prior loss.
The [history rollover variant](production-udp-offload-service.md#aggregate-history-rollover)
crosses two 4,096-ID boundaries in one process. Require unique payload/fact/group
identities, complete groups in every window and a final 16-segment recovery;
resource sampling in this paced run is not a throughput or leak-freedom result.
The [multi-CPU variant](production-udp-offload-service.md#multi-cpu-interleaving)
requires actual egress CPU binding, overlapping native clients, observed producer
interleaving and complete groups across the 512-record consume boundary. Freeze
before expensive replay: latest-window files are not a durable history queue.
Its [small-ring recovery variant](production-udp-offload-service.md#multi-cpu-ring-loss-and-recovery)
requires native I/O success despite injected observation loss, no published
partial group, idle cleanup without traffic, same-socket two-segment recovery,
and exit 3 after recovery. Never report the induced drop ratio as throughput.
The [mixed-budget variant](production-udp-offload-service.md#mixed-ring-and-budget-pressure)
also requires that a budget-refused probe leave pending and retained counts
unchanged; idle expiry must charge only the admitted partial members.

The [formal packet/socket boundary check](production-udp-boundaries.md) adds
empty/short/large native UDP payloads, unconnected clients and servers, and
descendant cgroups on IPv4/IPv6. Require exact bounded prefixes and full lengths,
absence of stale cached bytes after a large-to-short transition, wrong-port and
outside-scope negatives, replay, final counters and cleanup. Full client/server
I/O equality is not a claim that the product retained bytes beyond its prefix.

Count a capability by its evidence chain, not by the number of package files:
real target response -> owned kernel identity/bytes -> runtime facts -> existing
package stages -> replay -> negative controls -> cleanup and fresh capture.
Keep packet-local candidates separate from framed, origin-checked conclusions.
Client responses and target logs are independent oracles, never replacement facts.

The HTTP and FTP/LDAP fixtures cover different response framing on IPv4 TCP;
the UDP/DNS fixture adds bounded bidirectional datagram correctness, and the
PostgreSQL/Redis and MySQL/Memcached fixtures add real database/cache errors and
subsequent recovery. Mosquitto/NATS add bounded broker session and message exchange
coverage, not whole messaging-system acceptance.
Next breadth work should target IPv6, broader UDP, encrypted-transport
observability and additional database/cache protocols or advanced exchanges.
General TCP reassembly, localized/reordered PostgreSQL errors, TLS/SCRAM,
extended queries, RESP3/cluster/persistence, MySQL caching-SHA2/auth switching/
prepared statements, Memcached text/meta/SASL and database/cache performance remain
separate gates: neither the hour-scale load proof nor the protocol registry
count closes them. A failed or unsupported row stays visible rather than
becoming a skip-pass.

For runtime batch profiling, compare wall time with `CLOCK_THREAD_CPUTIME_ID`.
Batch stages sample every call; conversion and ingestion sample every 257th
call, avoiding a fixed position in the 256-fact batch. Only paired samples are
compared: sampled CPU totals must not be treated as whole-stage totals. Timers
include their own overhead, which dominates very short operations. The ignored
`profile_runtime_sink_stages` fixture includes an empty-timer calibration and
test-only thread-local allocation counts (requested bytes, not RSS).
It separately measures sink teardown, including the final retained buffers;
that one-time cleanup is outside the fixed-input timed region.

Use identical fixed input under separate CPU quotas before attributing long
release times to allocation work. Wall-minus-thread-CPU is a non-CPU residual,
not a direct quota-wait counter; it can include preemption, blocking and timer
overhead. Cgroup `cpu.stat` covers the whole group, not one consumer or stage.
Preserve both the CPU/wall pairs and cgroup counter deltas, then confirm any
optimization in real capture without the test allocation counter. Do not run
builds or regression tests concurrently with live performance measurements.
The measurement semantics follow the Linux [thread CPU clock documentation](https://man7.org/linux/man-pages/man3/clock_gettime.3.html)
and [cgroup CPU controller documentation](https://www.kernel.org/doc/html/latest/admin-guide/cgroup-v2.html).

See the [native command map](script-entrypoints.md) for command arguments and
evidence paths. Record source revision, target identity, kernel, configuration
and per-stage `passed`/`failed`/`skipped` outcomes. Missing privileges or absent
hardware are explicit gaps, never a pass. The cleanup's local compile and
contract results are not evidence that these Linux stages have already run.

## Validation Context

This is the bridge between:

- contract freeze
- benchmark acceptance
- current release judgment for the active `2.10.x` line

For the sealed `1.0.0` release posture and the final pre-stable checkpoint,
see [1.0.0 release posture](history/v1.0.0.md) and
[the pre-stable checkpoint](history/v0.20.x.md).

For the short running record of what this validation has already shown in
practice, see [field findings](field-findings.md).

For the shorter goal-based script map that now sits above the individual
validation shelves, see
[native validation commands](script-entrypoints.md).

For the concrete release gate, packaged artifact checklist, and ship/no-ship
decision shelf, use
[release checklist](release-checklist.md).

## Role In The Shelf

Treat this page as the validation-program page for the active line.

Use it when the question is:

- what kinds of validation should we still be running repeatedly?
- which scenario families matter most for trust in the current release?
- what counts as strong enough validation evidence versus shallow smoke?

Do not use this page as:

- the shortest ship/no-ship checklist
- the current release claim in one paragraph
- the running record of what already passed

For those, use:

- [Release checklist](release-checklist.md)
- [1.0.0 release posture](history/v1.0.0.md)
- [Pre-stable checkpoint](history/v0.20.x.md)
- [Field findings](field-findings.md)

## Companion Shelves

- [Field findings](field-findings.md)
  for the short evidence log of what this validation line has already shown
- [Release checklist](release-checklist.md)
  for the shortest current release gate
- [1.0.0 release posture](history/v1.0.0.md)
  for the stable line's intended claim and scope
- [Pre-stable checkpoint](history/v0.20.x.md)
  for the final pre-stable sealing context
- [Protocol and host-validation baseline](history/v0.18.x.md)
  for the protocol breadth and physical-host validation baseline this line
  inherits

## Current Prelaunch Scope

Keep the current `2.10.x` field-validation line intentionally narrow.

The question is not "what else could `gewyvern` support".

The question is:

- what most improves trust in the current stable release line
- what should stay frozen until the next deliberate contract change

### Do Next

1. Deepen high-frequency protocol stability:
   - `HTTP / HTTPS / TLS`
   - `DNS`
   - `SSH`
   - `SOCKS5 / proxy`
   - `MySQL / PostgreSQL`
   - `QUIC / HTTP/3`
2. Strengthen mixed-flow conservatism:
   - `DNS + TLS + HTTP`
   - `proxy auth + upstream request`
   - `QUIC + HTTP/3`
3. Keep debugger cross-validation as release evidence:
   - runtime summary JSON
   - debugger-console JSON
   - `gewyc` envelope JSON
   - negative cases that must not overclaim
4. Tune built-in operator guidance only in small, standalone-useful ways:
   - `observe_more`
   - `manual_review`
   - `targeted_ready`
5. Accept only small IR improvements that reduce boilerplate or improve
   lowering/diagnostic stability.

### Do Not Expand Right Now

Keep the following out of the prelaunch scope:

- adding whole new protocol families for coverage alone
- introducing new major IR layers
- renaming the core diagnosis spine
- widening the DSL in ways that would reactivate registry churn

### Working Rule

Before taking a protocol or IR change, ask:

1. does this improve trust in a common operator workflow?
2. does this reduce ambiguity or drift in an already-supported high-frequency path?
3. can this be done without reactivating broad surface churn?

If the answer is "no", it probably belongs after the prelaunch line rather than
before it.

This section is about validation priority, not product marketing and not the
final ship decision. A line can have a clear posture and still need more field
validation repetitions before the release gate should be called green.

## What Counts As Validation

Validation here means:

- real CLI invocations
- long-lived `--serve` behavior
- socket ingest behavior
- repeated reading of `summary.json`, `analysis.json`, and target routing
- realistic protocol mixes and failure paths
- packaged Linux protocol behavior after real install

The packaged protocol path is no longer just the first high-frequency shelf.
It now also exercises a second grouped family covering:

- cache access and brokers:
  `Redis`, `MQTT`, `AMQP`
- auth and identity exchanges:
  `RADIUS`, `FTP`, `IMAP`, `POP3`, `Kerberos`
- management and signaling:
  `SNMP`, `RTSP`

It does not mean only unit tests or synthetic compiler checks.

Throughout this note, the script naming split is intentional:

- `smoke` means a lightweight bring-up or existence check
- `roundtrip` means one narrow end-to-end consumer path
- `validation` means a grouped expectation check for one surface family
- `summary` means a wrapper that runs several validations together

## Stability Anchors

For field validation, the main outputs we care about are:

- `primary_failure_*`
- `operator_guidance_*`
- `ambiguous`
- `competing_hypotheses`
- `pid_attribution_status`
- `process_network_profiles`
- `protocol_flows`

The question is not "does every byte stay identical".

The question is:

- does the diagnosis spine stay conservative
- does the next-step guidance stay coherent
- do the same classes of scenarios stay within an expected output range

## Validation Tracks

### 1. Standalone CLI Smoke

Purpose:

- confirm that a fresh local checkout still behaves like a usable standalone
  debugger

Current commands to keep exercising:

- `cargo run -- --demo udp --json --summary-only`
- `cargo run -- --dsl dsl/http_request_path.gewy --json --summary-only`
- `cargo run -p gewyc -- explain dsl/http_request_path.gewy --json`
- [scripts/validation/high_frequency_validation.sh](../scripts/validation/high_frequency_validation.sh)

Expected qualities:

- commands complete without operator guesswork
- JSON output contains the stable diagnosis spine
- compiler/debugging surfaces still expose `summary` and `next_step`

Registry-wide package validation should still be exercised, but it is a
separate track from the minimal standalone smoke path because it verifies the
scanned gewy package shelf as a whole rather than only the core runtime shell.

### 1b. Registry And Sweep Validation

Purpose:

- confirm that built-in scanned protocol packages remain compatible with the
  current stable compiler/runtime path

Current commands to keep exercising:

- `cargo run -- --list-protocols`
- `cargo run -- --scan-all --json --summary-only`
- [scripts/validation/registry_validation.sh](../scripts/validation/registry_validation.sh)

Expected qualities:

- registry scan completes without compiler/runtime breakage
- target enumeration and summary output remain operator-usable
- protocol package drift is discovered explicitly rather than being silently
  masked by the core runtime smoke path

The registry validator is intentionally more granular than `--scan-all`.

It checks each scanned package individually and distinguishes:

- command failure
- JSON-shape failure
- parse-stage failure
- validation-stage failure
- diagnostics-stage failure

That makes it a better first stop when the registry shelf drifts.

### 2. Socket Session Validation

Purpose:

- confirm that the standalone service shape still works without external
  orchestration

Current commands to keep exercising:

- `cargo run --quiet --bin gewyvern_validate -- socket-roundtrip`
  Socket session roundtrip through the standalone ingest path. The legacy
  [scripts/demos/socket_roundtrip_demo.sh](../scripts/demos/socket_roundtrip_demo.sh)
  wrapper remains for older automation.
- [scripts/validation/runtime_operator_validation.sh](../scripts/validation/runtime_operator_validation.sh)
  Broader serve/API/runtime operator validation path.
- local `--serve` plus read-only API usage

Pair this validation track with the operator-facing preflight at
[Security checklist](book/how-to-security-checklist.md)
so deployment intent and runtime behavior are checked together.

Expected qualities:

- bounded socket ingest still accepts healthy local sessions
- latest snapshot output is refreshed correctly
- malformed sessions do not kill the `--serve` loop
- operator-facing JSON remains readable after a real session path

This track may require local socket-bind permissions that are not available in
every sandboxed development environment. It should still be exercised
explicitly during field validation, but it is not part of the minimal default
smoke path.

### 3. Failure-Mode Validation

Purpose:

- confirm that important negative paths still land in stable diagnosis ranges

Core scenario families:

- direct protocol denial
- missing follow-up / no response
- setup incomplete
- semantic error
- ambiguous mixed-path cases

Expected stable range:

- `primary_failure_mode` stays within the expected family
- `primary_failure_confidence` stays within the expected confidence band
- `operator_guidance_action` stays aligned with the failure class
- `ambiguous` and `competing_hypotheses` appear when the runtime is refusing to
  over-collapse

### 4. Mixed-Flow Validation

Purpose:

- confirm that realistic mixed evidence does not cause overconfident collapse

Core scenario families:

- `DNS + TLS + HTTP`
- `proxy auth + upstream request`
- `QUIC + HTTP/3`

Expected stable range:

- the runtime may choose a different primary module candidate over time only if
  the result remains conservative
- `ambiguous=true` and low-confidence summaries are acceptable here
- stronger direct-signal collapse is only acceptable when the evidence is
  actually stronger

### 5. Long-Lived Service Validation

Purpose:

- confirm that `--serve` remains useful as a standalone latest-snapshot
  analysis service

Core things to observe:

- later sessions replace earlier latest snapshots cleanly
- bad sessions do not kill the serve loop
- read-only API behavior remains coherent
- degraded/external-engine failure behavior stays additive, not catastrophic
- packaged Linux installs can pass the same standalone runtime checks inside
  clean containers

## Initial Acceptance Rules

For this phase, treat the following as pass conditions:

1. the standalone smoke path completes locally
2. the socket roundtrip path still produces a usable JSON export
3. failure-path outputs remain inside an expected conservative range
4. mixed-flow outputs do not silently become overconfident
5. long-lived service behavior stays additive and bounded

## Initial Smoke Entry Point

The current local smoke entry point is:

- `cargo run --quiet --bin gewyvern_validate -- field-smoke`
- `cargo run --quiet --bin gewyvern_validate -- high-frequency`
- `cargo run --quiet --bin gewyvern_validate -- release-container-check`
- `cargo run --quiet --bin gewyvern_validate -- container-validation-summary`
- `cargo run --quiet --bin gewyvern_validate -- container-protocol-validation`
- `cargo run --quiet --bin gewyvern_validate -- container-operator-path-validation`
- `cargo run --quiet --bin gewyvern_validate -- registry`
- `cargo run --quiet --bin gewyvern_validate -- runtime-operator`
- `cargo run --quiet --bin gewyvern_validate -- container-runtime-validation`
- [scripts/validation/field_validation_smoke.sh](../scripts/validation/field_validation_smoke.sh)
- [scripts/validation/high_frequency_validation.sh](../scripts/validation/high_frequency_validation.sh)
- [scripts/packaging/release_container_check.sh](../scripts/packaging/release_container_check.sh)
- [scripts/packaging/container_validation_summary.sh](../scripts/packaging/container_validation_summary.sh)
- [scripts/packaging/container_protocol_validation.sh](../scripts/packaging/container_protocol_validation.sh)
- [scripts/packaging/container_operator_path_validation.sh](../scripts/packaging/container_operator_path_validation.sh)
- [scripts/validation/registry_validation.sh](../scripts/validation/registry_validation.sh)
- [scripts/validation/runtime_operator_validation.sh](../scripts/validation/runtime_operator_validation.sh)
- [scripts/packaging/container_runtime_validation.sh](../scripts/packaging/container_runtime_validation.sh)
- [Release checklist](release-checklist.md)
  Release-facing packaged and multi-project gate.

It is intentionally small.

It is not the whole field-validation program.

It is the shortest repeatable check that:

- the standalone CLI still works
- the compiler/debugger surface still works
- socket roundtrip still works

The high-frequency validator is the shortest repeatable check that:

- common operator paths still map to the expected primary module families
- mixed-flow regression tests still preserve conservative collapse
- built-in operator guidance remains coherent on high-frequency standalone paths

The container validation summary is the shortest repeatable check that:

- packaged Linux container validation can be run from one entrypoint
- packaged protocol validation and packaged operator-path validation stay in
  sync as a single routine

The release container check is the shortest repeatable check that:

- packaged install, runtime, protocol, and operator-path validation can all be
  exercised from one release-minded entrypoint
- the prelaunch Linux packaging path can be treated like a single checklist
  step rather than a loose collection of commands
- the current line is being validated against freshly rebuilt native artifacts,
  not only whatever package output happened to already exist under
  `target/packages`

The exact packaged release gate, rebuild order, and three-module collaboration
gate are intentionally described in
[Release checklist](release-checklist.md)
rather than duplicated here. This page treats them as one validation track
inside the wider field-validation program.

The container protocol validator is the shortest repeatable check that packaged
protocol support still works after native install, including grouped
high-frequency protocol families and packaged `--scan-all` outside the
development host.

The registry validator is the shortest repeatable check that scanned protocol
packages still compile through the current path, machine-facing compiler JSON
has not silently drifted, and failures are isolated to concrete packages
instead of only surfacing as a broad `--scan-all` break.

The runtime/operator validator is the shortest repeatable check that live
`--serve` plus the read-only API work on a clean local bind, repeated
socket-fed sessions refresh the latest snapshot, and operator-facing
`summary.json`, `export.json`, and `analysis.json` stay readable through a real
service workflow.

The container runtime validator is the shortest repeatable check that the
packaged Linux runtime still works after a real install step, `--serve`,
socket ingest, and the read-only API stay coherent in clean Linux
environments, and malformed ingest does not kill the packaged service loop.

The container operator-path validator is the shortest repeatable check that
packaged Linux installs preserve high-value operator-path protocol chains and
that denied or setup-incomplete demos do not over-collapse into stronger
failure claims than the current evidence supports.

## What This Phase Still Does Not Replace

This note does not replace:

- full regression tests
- benchmark acceptance
- real operator feedback
- release gate judgment
- the dedicated multi-project collaboration gate with `etragon` and `leserpent`

It exists so the active `2.10.x` line has a concrete "keep validating for
real" shelf rather
than only architecture cleanup.

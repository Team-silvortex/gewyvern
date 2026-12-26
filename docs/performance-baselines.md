# Performance Baselines

These are lightweight local baselines for CLI workloads and the current ignored benchmark tests.
They now serve two purposes:

- a practical comparison point for day-to-day optimization work
- the comparison baseline established during `0.19.x` and retained for
  `1.0.0` runtime and report performance

They are still not a promise that every machine will produce identical
numbers.

They are the agreed local reference point for deciding whether a change keeps
`gewyvern` within its currently accepted operational envelope.

## Offline Debug Session

The `2026-12-26` comparison used Rust 1.98.0 and 363 built-in synthetic
targets. Both binaries included the same saved-DNS reader. The change under
test replaced repeated per-target registry discovery with batch-local export
and rendering contexts, and reused the first ranked target for the focus.
These are end-to-end process times, **not** packet capture throughput.

```sh
gewyvern --scan-all --debug-session
gewyvern --scan-all --debug-session --json
```

| Build and sample | Output | Before | After | Stdout bytes |
| --- | --- | ---: | ---: | ---: |
| macOS arm64 release, median of 3 | Text | 58.175 s | 0.435 s | 70,092 |
| macOS arm64 release, median of 3 | JSON | 83.623 s | 0.440 s | 530,484 |
| Codex Cloud Linux x86_64 lean, one pair | Text | 22.585 s | 1.475 s | 70,092 |
| Codex Cloud Linux x86_64 lean, one pair | JSON | 32.052 s | 1.591 s | 530,484 |

Use isolated configuration, data, cache and state roots. Capture stdout
without terminal rendering; compare exit status, stderr and all bytes within
each mode. The macOS run alternated binary and mode order. All comparisons
matched, including `scan:cassandra:error` as first target and focus. Do not
compare absolute times across build profiles or use them as CI thresholds.

### Socket Service Publication

On the same macOS release build, a local producer submitted four identical
synthetic fact windows to the CLI with its API enabled and the full 70-family
registry. Each measurement starts before sending the window and ends when
the committed history index names the new timestamp, not when the in-memory
API first responds. These are individual runs with separate temporary state
roots, not percentiles or an upper bound.

| Window | Before | After |
| --- | ---: | ---: |
| First publication | 6.288 s | 5.233 s |
| Unchanged catalog, second window | 6.140 s | 3.790 s |
| Unchanged catalog, third window | 6.150 s | 3.003 s |
| Replace an altered latest DNS entry | 6.118 s | 3.086 s |

The latest DNS UDP surface kept its inode through the two unchanged
refreshes. The fourth publication replaced the altered file. Its bytes
matched the first window and the independently stored history file in
every check. The initial publication can still exceed five seconds.
The [external recovery test](../tests/external_analysis_recovery_tdd.rs)
therefore exercises the real service with the DNS family alone when
checking the engine's five-second retry interval. A full-registry
durability run measures different work.

### Saved DNS Reader

```sh
cargo test --release --locked -p gewyvern --test dns_error_runtime_tdd evidence::large_saved_window -- --exact --ignored --nocapture
```

On macOS arm64 the in-memory reader took a median of 14.66 ms over seven
iterations for 5,795,069 bytes, 4,096 facts and 2,048 pairs. This excludes
file reads and fixture generation. A separate process-level comparison of
two reader implementations used 32,768 facts and compared all 18 CLI
reports byte-for-byte. After two warm-ups per build, median peak RSS went
from 88.47 to 77.58 MiB. Median wall time was 215.5 vs 219.2 ms; this was a
memory improvement, not a demonstrated latency improvement.

### Saved HTTP/1.1 Reader

```sh
cargo test --release --locked -p gewyvern --test http_tdd evidence::capacity::grouped_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, both synthetic reports contained 64
connections, 512 completed transactions and the capture CLI's derived
summary. In three consecutive runs without other local test jobs, the
median of seven in-memory reads after one warm-up ranged from 0.55 to
0.56 ms for one method and status (108,002 bytes), and from 10.68 to
10.97 ms for seven methods and 400 statuses (1,646,541 bytes).
This exercises grouped recomputation, not a typical traffic mix. It
excludes fixture preparation, file I/O, process startup and final JSON
encoding. These are observations, not a CI threshold or live throughput.

### Saved Redis RESP2 Reader

```sh
cargo test --release --locked -p gewyvern --test redis_evidence_tdd capacity::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, five consecutive runs of the
[offline reader](redis-evidence.md) after the other local test jobs
finished gave these ranges. Each run used one warm-up and the median of
seven calls to `diagnose`. Each input contained 64 synthetic connections.

| Input | JSON bytes | In-memory median range |
| --- | ---: | ---: |
| 2,048 one-byte bulk descriptors | 76,202 | 0.213 to 0.230 ms |
| 2,048 16 MiB bulk descriptors | 90,730 | 0.223 to 0.239 ms |
| 512 measured serial exchanges | 52,102 | 0.186 to 0.200 ms |

The second report declares 32 GiB in total but contains no bulk bodies.
The times exclude process startup, fixture preparation, disk reads and
output encoding. Separately, `/usr/bin/time -l` on the release CLI in text
mode reported median peak RSS of 3.22 and 3.23 MiB for the first two
cases, respectively (alternating inputs, two warm-ups then seven processes
per case). These are not live Redis performance figures or CI thresholds.

### Saved PostgreSQL Reader

```sh
cargo test --release --locked -p gewyvern --test postgres_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, five consecutive release runs after the
other local test jobs finished gave the following ranges. Each used one
warm-up and the median of seven in-memory calls to
[`diagnose`](postgres-evidence.md). Both inputs contain 64 synthetic connections.

| Input | Events | JSON bytes | Median range |
| --- | ---: | ---: | ---: |
| Backend reports, including repeated failed states | 2,048 | 89,967 | 0.97 to 1.48 ms |
| Ordered exchange traces, including 2,880 Sync/Ready pairs and 960 errors | 16,384 | 387,720 | 4.41 to 4.91 ms |

This excludes fixture construction, process startup, disk I/O and final
output serialization. It measures neither PostgreSQL latency nor live
capture throughput. There is no CI time threshold.

### Saved MySQL Reader

```sh
cargo test --release --locked -p gewyvern --test mysql_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, five consecutive runs of the
[offline reader](mysql-evidence.md) used one warm-up and the median of
seven in-memory calls to `diagnose` per input. Each input has 64 synthetic
connections.

| Input | Events | JSON bytes | Median range |
| --- | ---: | ---: | ---: |
| Backend reports with NULL, empty rows and command errors | 2,048 | 77,997 | 0.409 to 0.507 ms |
| Ordered traces with 1,024 prepares, 2,048 executes and 1,024 errors | 16,384 | 591,050 | 2.97 to 3.58 ms |

These figures exclude fixture construction, process startup, file reads
and output serialization. They are not live MySQL timings or CI thresholds.

### Saved Memcached Reader

```sh
cargo test --release --locked -p gewyvern --test memcached_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, five runs of the
[offline reader](memcached-evidence.md) used 64 synthetic connections.
Each run warmed up once per input, then took the median of 21 in-memory
calls including decoding, consistency checks, report construction and drop.

| Input | Events | JSON bytes | Median range |
| --- | ---: | ---: | ---: |
| Saved GETQ hits, lengths only | 2,048 | 151,912 | 0.757 to 0.978 ms |
| Ordered traces with 128 GETQ requests per connection and replies in reverse order | 16,384 | 987,405 | 6.44 to 7.70 ms |

In five alternating pairs against the first local implementation, decoding
fields directly instead of buffering tagged events and borrowing unescaped
operation names reduced the trace median of medians from 11.24 to 7.03 ms.
This compares two development builds, not two releases. It excludes file
I/O, fixture generation, process startup and rendering. These are not live
cache timings or CI thresholds.

### Saved MQTT Reader

```sh
cargo test --release --locked -p gewyvern --test mqtt_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, five alternating pairs of local Release
executables processed the same 64-connection [MQTT inputs](mqtt-evidence.md).
Each invocation warms up once per input, then takes the median of 21
in-memory calls to `diagnose`, including report construction and drop.
The two timing columns are medians of those five medians.

| Synthetic input | Events | JSON bytes | Buffered tag | Direct fields |
| --- | ---: | ---: | ---: | ---: |
| Broker CONNACK and QoS 0 PUBLISH metadata | 2,048 | 198,947 | 1.174 ms | 0.796 ms |
| Ordered trace, 8,128 QoS 1 exchanges with reverse-order PUBACKs | 16,384 | 1,420,347 | 9.555 ms | 7.552 ms |

The direct decoder borrows unescaped tags and checks field sets without
buffering a tagged JSON object per frame. This compares two development
implementations, not released versions. It excludes fixture generation,
process startup, file I/O and rendering. These are not live broker
measurements or a pass threshold.

### Saved HTTP/2 Reader

```sh
cargo test --release --locked -p gewyvern --test http2_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, three batches (5, 9 and 9 alternating
pairs) used 64 synthetic connections per [HTTP/2 input](http2-evidence.md).
Each Release run warmed up once, then measured 21 in-memory calls to
`diagnose` including validation, report construction and drop. The table
gives the median of all 23 run medians per implementation.

| Input | Events | JSON bytes | Initial implementation | Direct fields and active sending halves |
| --- | ---: | ---: | ---: | ---: |
| 24 DATA events per direction per socket | 3,072 | 326,305 | 1.513 ms | 1.248 ms |
| 128 requests per socket, final headers in reverse order | 16,384 | 1,533,954 | 10.971 ms | 10.292 ms |

The direct reader borrows unescaped tags, validates fields without buffering
each tagged frame, and retires sender budgets as streams close. Its batch
medians varied from 0.982 to 1.621 ms for DATA and 6.244 to 17.020 ms for
ordered requests. The last batch also used the shared report-kind check.
These development measurements are sensitive to host load, not a release
comparison or a CI threshold. They exclude fixture construction, startup,
file I/O, serialization and live capture.

### Saved gRPC Reader

```sh
cargo test --release --locked -p gewyvern --test grpc_evidence_tdd limits::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, nine Release runs of the
[gRPC reader](grpc-evidence.md) used 64 synthetic connections per input.
Each run warmed up once, then timed 21 in-memory calls to `diagnose`.
The last two columns summarize the nine run medians.

| Ordered metadata | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| 8,192 requests, reverse-order Trailers-Only responses, half with nonzero status | 1,832,961 | 9.682 ms | 9.235 to 9.788 ms |
| 32,768 empty response messages, 32 prefixes per DATA | 1,486,401 | 4.534 ms | 4.469 to 5.842 ms |

These measurements include HTTP/2 correlation, gRPC message accounting,
report construction and drop. They exclude fixture preparation, process
startup, file access, JSON output and any network activity. They are not
RPC latencies, live capture rates or CI thresholds.

### Saved OTLP Reader

```sh
cargo test --release --locked -p gewyvern --test otlp_evidence_tdd windows::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, 27 Release runs of the
[OTLP reader](otlp-evidence.md) each warmed up once per input, then
timed 21 calls to `diagnose`. The last two columns summarize the 27
run medians. Inputs are [synthetic metadata](../tests/otlp_evidence_tdd/windows.rs).

| Saved export evidence | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| 512 rolling HTTP/1.1 pairs, int64 counter extremes | 246,245 | 2.014 ms | 1.617 to 2.907 ms |
| 8,192 empty HTTP/2 exports, reverse response order | 3,000,152 | 33.698 ms | 28.915 to 48.685 ms |
| 5 gRPC exports across 2 connections, mixed outcomes | 4,191 | 43.375 us | 37.333 to 71.208 us |

Includes transport validation, association, OTLP totals and report drop.
Excludes fixture generation, file I/O, CLI startup, output serialization
and network activity. These are not exporter timings or CI thresholds.

### Saved Kafka Produce Reader

```sh
cargo test --release --locked -p gewyvern --test kafka_evidence_tdd windows::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, each of 9 Release runs warmed up the
[Kafka reader](kafka-evidence.md) once per [synthetic input](../tests/kafka_evidence_tdd/windows.rs)
and timed 21 calls to `diagnose`. The last two columns summarize the
9 run medians.

| Saved Produce evidence | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| 4 requests on 2 connections, mixed outcomes | 2,038 | 17.542 us | 14.750 to 19.792 us |
| 8,192 pairs on 64 connections, 1 partition per request | 1,895,562 | 20.676 ms | 19.146 to 21.969 ms |
| 64 retry chains of 128 attempts, reversed partition replies | 1,310,523 | 11.629 ms | 9.357 to 12.453 ms |

Includes validation, request and retry association, aggregation and report
drop. Excludes input generation, file I/O, CLI startup, output serialization
and network activity. These are not broker latencies or CI thresholds.

Separately, `/usr/bin/time -l` measured peak RSS for one text-mode
`gewyvern evidence kafka --report` process per build, reading the same
8,192-pair file (1,895,563 bytes with a trailing newline). Using the
bounded sequence length hint instead of reserving 64 slots for every
single-partition frame reduced observed RSS from 54.0 to 11.2 MiB
(Release) and 57.8 to 16.6 MiB (lean). Text and JSON results matched
before and after. This is a single workload, not a general memory bound.

### Saved AMQP Reader

```sh
cargo test --release --locked -p gewyvern --test amqp_evidence_tdd windows::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, each of 9 Release runs warmed up the
[AMQP 0-9-1 reader](amqp-evidence.md) once per [synthetic input](../tests/amqp_evidence_tdd/windows.rs)
and timed 21 calls to `diagnose`. The last two columns summarize the
9 run medians.

| Saved channel evidence | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| 2 connections, 4 channel lifetimes, mixed outcomes | 2,445 | 9.958 us | 8.583 to 10.708 us |
| 64 connections, 8,064 publishes and 8,064 deliveries, bulk replies | 1,738,884 | 6.925 ms | 5.997 to 7.127 ms |
| 8,192 channels on 64 connections, confirmations in reverse order | 1,658,244 | 6.965 ms | 6.417 to 7.531 ms |

Includes validation, matching, aggregation and report drop. Excludes input
generation, file I/O, CLI startup, output serialization and network activity.
These are not broker timings or CI thresholds.

Looking up explicit references in the ordered request list instead of a
second index, and sizing event links for one request initially, changed
the 16,384-event mixed median from 7.883 to 6.925 ms. The small input did
not show a clear improvement. Separately, `/usr/bin/time -l` measured
peak RSS of 11.0 and 9.9 MiB respectively in one Release text-mode CLI
process per build reading the mixed file (1,738,885 bytes with a trailing
newline). Both text and JSON output matched. This single comparison is
not a memory bound.

### Saved Core NATS Reader

```sh
cargo test --release --locked -p gewyvern --test nats_evidence_tdd windows::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, each of 9 Release runs warmed up the
[Core NATS reader](nats-evidence.md) once per [synthetic input](../tests/nats_evidence_tdd/windows.rs)
and timed 21 calls to `diagnose`. These are the median and range of the
9 run medians, including decoding, ordering, correlation and report drop.

| Saved exchange evidence | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| 3 publications, 5 subscriptions, 2 groups | 1,993 | 15.459 us | 14.541 to 17.500 us |
| 8,128 equal-size publications to one queue on 64 connections | 1,553,236 | 11.889 ms | 11.301 to 13.874 ms |
| 5,440 outstanding requests, response publications in reverse order | 1,569,486 | 13.216 ms | 12.373 to 17.319 ms |

Excludes input generation, CLI startup, file I/O, serialization and network
activity. These are not broker latencies or CI thresholds.

Separately, sorting event positions rather than moving whole frames and
sharing compact subject tokens reduced peak RSS from 18.4 to 14.1 MiB
in one Release text-mode CLI process per build (`/usr/bin/time -l`,
request window with a trailing newline). Both text and JSON output matched
across that storage change. Timing ranges overlapped; this comparison
does not establish a speedup or an upper bound on memory use.

### Saved SMTP Reader

```sh
cargo test --release --locked -p gewyvern --test smtp_evidence_tdd windows::saved_window_profile -- --exact --ignored --nocapture
```

On macOS arm64 with Rust 1.98.0, each of 27 Release runs warmed up the
[SMTP reader](smtp-evidence.md) once per [synthetic input](../tests/smtp_evidence_tdd/windows.rs)
and timed 21 calls to `diagnose`. The table shows the median and range
of those 27 medians, including decoding, reply matching, transaction
accounting and report drop.

| Saved exchange evidence | JSON bytes | Median | Range |
| --- | ---: | ---: | ---: |
| One mixed envelope, three recipients | 682 | 4.209 us | 3.459 to 7.416 us |
| 64 pipelines of 125 RCPTs, 8,000 decisions | 572,865 | 3.196 ms | 2.702 to 5.414 ms |
| 64 connections, 2,048 alternating failures and successes | 458,753 | 2.775 ms | 2.394 to 3.179 ms |

The last two rows each contain 16,384 events. Input generation, file I/O,
CLI startup and serialization are excluded. This is neither SMTP latency
nor live capture performance, and the timings are not CI thresholds.

## Native Build Workflow Baseline

The `2026-08-28` macOS arm64 calibration used an 8-logical-CPU, 16 GiB host,
Rust `1.94.1`, locked dependencies, fresh target directories, and
`CARGO_INCREMENTAL=0`. This isolates compiler work from a preheated incremental
cache; day-to-day rebuilds should be faster.

| Rust path | Wall time | User CPU | Target allocation |
| --- | ---: | ---: | ---: |
| Full-debug workspace build | `35.89 s` | `138.45 s` | `1.2 GiB` |
| Line-table workspace build | `35.08 s` | `108.92 s` | `942 MiB` |
| Line-table workspace check | `15.59 s` | `44.93 s` | not comparable to linked output |

The lighter profile reduced compiler CPU by `21.3%` and physical target usage
by roughly one fifth; parallel critical-path work limited the cold wall-time
change to `2.3%`. Skipping Rust code generation and linking through
`cargo dev check` reduced cold wall time by `56.6%`. A separately cleaned .NET
comparison reduced the control stage from `5.86 s` for the solution, which also
compiled test projects, to `4.69 s` for the production control project
(`20.0%`). Full `cargo dev build`, workspace tests, and release gates remain the
required paths whenever runnable artifacts or release evidence are needed.

The complete cross-stack command took `22.619 s` when the control project first
needed a locked restore (`17.25 s` of that stage). Its immediate warm rerun
correctly selected `--no-restore`: Rust check, control, and desktop finished in
`0.184 / 0.757 / 1.102 s`, with `1.106 s` total parallel wall time.
After the runnable Rust artifacts were populated, the corresponding no-change
`cargo dev build` reused all three stacks in `1.065 s`.

The same calibration compared the 167 protocol runtime IR cases as 24
standalone Cargo integration crates and as one module-based integration crate.
Both cold measurements used a fresh target directory and `CARGO_INCREMENTAL=0`.

| Protocol runtime test layout | Cold no-run wall | User CPU | Target footprint | Linked test payload |
| --- | ---: | ---: | ---: | ---: |
| 24 standalone targets | `24.27 s` | `78.67 s` | `741 MiB` | `~196 MiB` |
| 1 consolidated target | `21.28 s` | `72.89 s` | `550 MiB` | `~9 MiB` |

Consolidation reduced cold wall time by `12.3%`, isolated target usage by
`25.8%`, and linked test payload by roughly `95.4%`. The test body files remain
separate under `tests/protocol_runtime_cases/`, so narrow runs use the original
family name as a module filter rather than paying for a separate executable.

## Leserpent 2 Named Benchmark Shelf

Run `gewyvern_validate leserpent-benchmark` to measure the bounded
Leserpent runtime, renderer-neutral UI IR, and release binary surfaces. The
shelf enforces broad disaster-regression budgets and retains exact measurements
for same-host-class trend comparison. Timing values from unrelated machines are
not directly comparable.

The fixed workload contains 16 fresh SQLite opens, 2,000 list queries over 256
runtimes, 10,000 effects inserted as batches of 100, and 100 iterations over a
1,539-node UI document. The UI phase measures document generation, diff,
apply, JSON encode, and JSON decode separately while retaining the combined
diff-plus-apply and encode-plus-decode metrics. A separate .NET Release probe runs
500 iterations comparing a 256-log full workspace compose with an 8-log
incremental compose-and-merge while retaining a 256-entry result. The .NET
workload uses a proof-local artifacts root, so it can run beside parity,
accessibility, or AOT without sharing project intermediates. It also builds the native
`leserpent` and `leserpentd` release binaries and applies a 32 MiB
per-binary ceiling.

The human-readable command reports five numbered phases before starting each
workload; `--json` mode suppresses those progress lines so stdout remains a
machine contract. Shared Cargo subprocesses are bounded at 30 minutes and the
small .NET workspace-log phase is bounded at 5 minutes. The AOT,
accessibility, parity/recovery, and locked .NET proof subprocesses now use the
same bounded runner: tool probes stop after 30 seconds, GUI fixtures after 5
minutes, and builds or suites after 30 minutes. Native field, demo, lifecycle,
and operator socket helpers stop after 30 seconds; the external-analysis demo
stops after 5 minutes. Captured stdout and stderr are each capped at 32 MiB. A
blocked compiler, runaway output stream, build server, or host integration
therefore fails with the named phase and limit instead of leaving a release job
waiting indefinitely or exhausting operator memory.

Current `2026-07-18` references:

| Host | Cold open p95 | List p50 | 10k enqueue | UI document p50 | UI patch p50 | UI codec p50 | CLI / daemon |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| macOS arm64 | `13.411 ms` | `0.111 ms` | `310.687 ms` / `32.2k/s` | `1.540 ms` | `17.314 ms` | `4.411 ms` | `2.51 / 5.65 MiB` |
| Linux x86_64 | `14.982 ms` | `1.078 ms` | `376.523 ms` / `26.6k/s` | `0.458 ms` | `4.649 ms` | `1.281 ms` | `1.07 / 3.85 MiB` |

Evidence lives under `target/validation/leserpent-benchmark/` and the
physical Linux copy under
`target/validation/leserpent-benchmark-linux-x64/`.

A `2026-08-11` macOS arm64 run after the bounded-subprocess hardening passed
the complete shelf: SQLite cold-open p95 was `20.190 ms`, runtime-list p50 was
`0.095 ms`, and 10,000 effects took `382.030 ms` (`26.2k/s`). The language
pipeline p50 was `0.255 ms`; UI document/patch/codec p50 values were
`1.184 / 2.510 / 3.323 ms`. Incremental workspace-log projection took
`0.212 ms`, `15.6%` of the full path, with a `9.5%` allocation ratio. The CLI
and daemon binaries were `3,792,000 / 9,312,784` bytes.

A `2026-08-24` macOS arm64 allocation pass changed successful UI document and
patch validation to borrow node identifiers instead of allocating temporary
owned identifiers for every visited node. Across seven release-process samples
of the fixed workload, document generation fell from `0.742750` to `0.576750 ms`
(`22.3%`), patch-plus-apply from `1.586750` to `0.934958 ms` (`41.1%`), and
codec from `2.075792` to `1.839459 ms` (`11.4%`). The benchmark now also emits
standalone diff, apply, encode, and decode timings so later work can identify
which half of a combined path changed.

The same date's follow-up pass removed allocation-heavy identity checks and
duplicate continuation semantic validation from the 64-branch Leselang VM
start path. Across seven release-process samples, VM start fell from `0.125125` to
`0.113417 ms` (`9.4%`) and the complete language pipeline from `0.182000` to
`0.164209 ms` (`9.8%`). The runtime effect queue now reuses cached SQLite
SELECT and INSERT statements inside each atomic enqueue batch. Ten alternating
same-host baseline/optimized pairs reduced the 10,000-effect median from
`167.844` to `115.426 ms` (`31.2%`) and raised median throughput from `59.6k/s`
to `86.6k/s`; this paired result is preferred over isolated runs because local
filesystem commit latency remains visibly noisy.

The core report pass on the same date made external-analysis snapshot JSON
lazy when no sidecar engine is configured and stopped allocating duplicate
profile strings during aggregation. Ten alternating same-host binary pairs
reduced the 200-snapshot median from `1101.081` to `862.733 ms` (`21.6%`). Scan
reports now resolve every target against one per-report protocol-registry
snapshot instead of recursively scanning and parsing the registry once per
target. A preserved pre-change binary took `39385.371 ms` for one precomputed
24-target JSON run; the optimized path has a seven-run median of `1626.549 ms`
(`95.9%` lower). The complete recomputing JSON path moved from a same-host
pre-change sample of `41389.666 ms` to a five-run median of `5737.565 ms`
(`86.1%` lower). This is request-local snapshot reuse, not a stale process-wide
cache, so registry changes remain visible to the next report. Service
publication carries the same surfaces through text, JSON, HTML, per-target
reports, and the API snapshot, and writes the selected CLI format without a
second analysis pass.

The `2026-08-24` GewyLang compiler pass reuses one immutable builtin fragment
registry, validates from the diagnostics already computed for the envelope,
and transfers parser/lowering values instead of cloning them between stages.
Ten alternating same-host baseline/optimized binary pairs reduced the binding
report median from `89.792` to `65.170 ms` (`27.4%`), explain from `44.422` to
`35.959 ms` (`19.1%`), and the complete envelope from `44.768` to `37.238 ms`
(`16.8%`). The frontend-only median remained effectively neutral at
`44.746/44.425 ms`; package lockfile generation was not changed by this pass.

The `2026-08-28` focused GewyLang frontend pass adds a 7,159-byte SMTP data-path
workload containing 41 merged steps and 16 program rules. Across seven
single-threaded release samples of 200 in-memory compilations, byte-oriented
placeholder scans, borrowed rule field names, and borrowed unescaped literals
reduced pure parse/lower from `126.975` to `71.449 ms` (`43.7%`) and the same
path with frontend projection from `134.654` to `74.181 ms` (`44.9%`). The
public owned binding/frontend contracts are unchanged; only temporary compiler
values borrow source text. Reproduce both measurements with:

```bash
cargo test --release --locked -p gewyc benchmark_gewylang_ -- --ignored --nocapture --test-threads=1
```

The same date's protocol-catalog pass replaces recursive directory walking and
redundant metadata/canonicalization calls with a budgeted iterative scan while
retaining symlink rejection, actual-content read limits, and package-root
confinement. Ten alternating baseline/current release-binary pairs of 20
complete strict scans over 361 manifests reduced the median from `451.082` to
`357.033 ms` (`20.8%`). A request-local
`ProtocolCatalogSnapshot` also lets batch callers scan once without creating a
stale process cache. Across five batches of 24 targets, the median fell from
`3662.819` for repeated standalone lookup to `143.938 ms` with one snapshot per
batch (`96.1%`) across seven final-implementation samples.

The `2026-08-29` GewyLang source-graph pass shares one immutable dependency map
across nested package contexts and stops canonicalizing roots that the package
resolver has already canonicalized. Ten alternating same-host release pairs on
a 24-module, 64-dependency package reduced 500 frontend compilations from an
`889.015 ms` median to `751.322 ms` (`15.5%`). The same path now enforces
regular-file actual-content reads and shared file-count, include-depth, and
aggregate-byte budgets for entry aliases and pipeline includes. Comment-free
sources use a borrowed normalization fast path, while files containing comments
retain the same layout-preserving semantics at every include level.

The same date's runtime-ledger pass replaces the full stable sort after every
accepted fact with an append fast path and a stable binary-insertion fallback
for genuinely out-of-order IDs. Ten alternating same-host test-binary pairs on
8,192 ordered facts reduced the ingest median from `299.352` to `0.795 ms`
(`99.7%`). Duplicate IDs retain arrival order, and out-of-order input remains
sorted. Flow reconstruction now borrows repeated fragment-source identifiers
before cloning the first occurrence; across 50 reconstructions of the same
8,192-fact, 256-flow input, the paired median fell from `149.925` to
`139.078 ms` (`7.2%`).

The follow-up evidence-reconstruction pass builds one borrowed FactId index and
uses it across program-flow and reason-chain construction, so each flow visits
only its own evidence instead of rescanning the complete ledger. The index
retains duplicate IDs and original input order, including for unsorted public
API inputs, without cloning fact envelopes. Ten alternating same-host
test-binary pairs reduced 10 program-flow reconstructions over 8,192 facts and
256 flows from `2897.740` to `72.931 ms` (`97.5%`), and 10 reason-chain
reconstructions from `2791.941` to `76.548 ms` (`97.3%`). Runtime export shares
the same index between both reconstruction stages.

The next complete-export pass avoids scanning the protocol registry when the
reconstructed flows use built-in operations that cannot produce protocol IR.
Custom protocol operations still resolve against the complete registry, but now
reuse one request-local summary snapshot for matching and surface projection.
Finding rules also prepare shared attach/rejection evidence once, and module
aggregation borrows grouping keys instead of cloning them twice. Ten alternating
same-host test-binary pairs reduced 10 complete exports of 7,936 facts across 256
process flows, each missing its required route stage, from `563.778` to
`188.872 ms` (`66.5%`). Every export retained 256 program flows, findings,
module findings, and reason chains; protocol IR correctly remained empty.

The following materialized-view pass relies on the runtime session invariant
that accepted facts are already window-filtered, letting flow, reason, and
export reconstruction borrow the authoritative ledger without cloning it.
Flow aggregation uses hash lookup followed by an explicit cookie sort, and
low-cardinality fragment sources are deduplicated in place before their final
deterministic sort. Ten alternating same-host binary pairs reduced direct flow
reconstruction from `142.079` to `119.015 ms` (`16.2%`), session flow snapshots
from `205.771` to `129.556 ms` (`37.0%`), and repeated borrowed exports from
`190.847` to `184.901 ms` (`3.1%`). A consuming export API additionally moves
one-shot session state into the bundle; against a baseline that already
contained the flow changes, its paired median fell from `186.518` to
`177.098 ms` (`5.1%`). Borrowed and consuming exports are parity-tested, and
production one-shot paths use the consuming form.

The diagnosis-projection pass then combines phase collection and last-phase
selection into one traversal while retaining the finding-first terminal-check
short circuit. Failure mode, detail, basis, and confidence share one normalized
stage/module context, with confidence derived directly from the already selected
basis. Process aggregation also borrows `(pid, comm)` lookup keys and allocates
its attention state only on the first transition. Ten alternating frozen/current
binary pairs reduced 200 analyses of the 256-flow workload from `1010.249` to
`881.959 ms` (`12.7%`); three alternating pairs reduced the complete 24-target
JSON scan report from `6842.968` to `6328.286 ms` (`7.5%`). The Codex host process
was concurrently above 150% CPU during these final samples, so they establish
the paired improvement but do not replace the quieter-host absolute regression
floors in the table below.

The `2026-07-18` macOS arm64 hybrid-log reference measured the 256-entry full
compose at `2.099 ms` p50 and `321,424` allocated bytes per iteration. The
8-entry incremental compose-and-merge measured `0.299 ms` and `30,488` bytes,
for timing/allocation ratios of `0.142 / 0.095`, while preserving a 256-entry
result. These ratios are same-host signals, not cross-machine promises.

The `2026-07-28` macOS arm64 UI diff optimization adds an O(n) path for
unchanged node topology while retaining the general insert/remove/move
algorithm. On the fixed 1,539-node, two-operation workload, patch-plus-apply p50
fell from `14.536 ms` to a three-run range of `2.104-2.242 ms` (median
`2.110 ms`, about 85.5% lower). The benchmark now requires exactly two patch
operations and caps patch p50 at four times document-generation p50, preventing
the former O(n²) behavior from hiding under the broad absolute budget.

The same date adds a first-class Leselang language workload: a 5,371-byte,
1,674-token program containing the maximum 64 declared `all` branches, sampled
500 times across parsing, HIR lowering, ephemeral VM start, and the complete
pipeline. Three alternating detached-HEAD/current pairs produced medians of
`0.0778/0.0451 ms` for parse, `0.0422/0.0285 ms` for HIR,
`0.4283/0.2076 ms` for VM start, and `0.5229/0.2974 ms` end to end. The
respective reductions are about 42%, 33%, 52%, and 43%. The optimized paths
avoid per-character decoding for ordinary unescaped strings, replace
per-entry tree allocations during name deduplication, and validate ephemeral
continuation encoding size without materializing discarded JSON bytes.

Measurement notes:

- date: `2026-05-20`
- host: local developer machine
- method: `bash scripts/perf/benchmark_summary.sh 3 <benchmark-filter>`
- value to compare first: `median`

## Release-Candidate Interpretation

For the active `2.9.x` line, the intended acceptance rule is:

- compare against the `median`
- judge regressions on the same developer-class machine, not across unrelated
  hosts
- treat small single-run noise as expected
- treat sustained or clearly visible regressions in the main hot paths as RC
  blockers until explained or accepted on purpose

The hot paths that matter most are:

- `benchmark_analysis_snapshot_large_protocol_flow_export`
- `benchmark_summary_json_large_protocol_flow_export`
- `benchmark_scan_report_json_large_protocol_flow_export`
- `benchmark_scan_report_text_large_protocol_flow_export`
- `benchmark_scan_report_html_large_protocol_flow_export`
- `benchmark_runtime_ingest_ordered_8192_facts`
- `benchmark_flow_reconstruction_8192_facts`
- `benchmark_runtime_flow_snapshots_8192_facts`
- `benchmark_program_flow_reconstruction_8192_facts`
- `benchmark_reason_chain_reconstruction_8192_facts`
- `benchmark_runtime_export_missing_route_7936_facts`
- `benchmark_runtime_one_shot_export_missing_route_7936_facts`

For `gewylang` / `gewyc`, the first useful compiler-facing benchmark family is:

- `benchmark_gewyc_binding_report_udp_process_debug`
- `benchmark_gewyc_frontend_report_udp_process_debug`
- `benchmark_gewyc_explain_report_udp_process_debug`
- `benchmark_gewyc_envelope_report_udp_process_debug`
- `benchmark_gewyc_lockfile_protocol_publish_package`
- `benchmark_protocol_registry_strict_scan`
- `benchmark_protocol_catalog_snapshot_batch_resolution`
- `benchmark_gewylang_parse_lower_smtp_data_path`
- `benchmark_gewylang_parse_lower_frontend_smtp_data_path`
- `benchmark_gewylang_package_include_graph`

The expected workflow before calling a release candidate acceptable is:

1. run the targeted benchmark with `scripts/perf/benchmark_summary.sh`
2. compare the new `median` against this table
3. if the result is materially worse, either fix it or explicitly accept the
   regression with intent
4. only then refresh this file

Current baselines:

| Benchmark | Median (ms) | Notes |
| --- | ---: | --- |
| `benchmark_analysis_snapshot_large_protocol_flow_export` | `862.733` | 200 iterations, 256 flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_analysis_snapshot_json_large_protocol_flow_export` | `139.603` | 200 iterations, precomputed snapshot |
| `benchmark_summary_json_large_protocol_flow_export` | `1009.468` | 200 iterations, single-target JSON surface, seven samples |
| `benchmark_findings_json_large_protocol_flow_export` | `77.081` | 200 iterations, single-target findings JSON |
| `benchmark_scan_report_json_large_protocol_flow_export` | `5737.565` | 40 iterations, 24 targets, 256 flows each, five samples |
| `benchmark_scan_report_json_precomputed_analysis_large_protocol_flow_export` | `1626.549` | 40 iterations, 24 targets, shared analysis and registry snapshots, seven samples |
| `benchmark_scan_report_text_large_protocol_flow_export` | `5684.507` | 40 iterations, 24 targets, 256 flows each, five samples |
| `benchmark_scan_report_html_large_protocol_flow_export` | `939.069` | 10 iterations, 12 targets, 256 flows each, seven samples |
| `benchmark_http_transactions_json_large_view` | `155.222` | 200 iterations, 256 synthetic HTTP transactions |
| `benchmark_http_transactions_text_large_view` | `78.767` | 200 iterations, 256 synthetic HTTP transactions |
| `benchmark_gewyc_binding_report_udp_process_debug` | `65.170` | 200 iterations, median of 10 optimized samples from alternating binary A/B |
| `benchmark_gewyc_frontend_report_udp_process_debug` | `44.425` | 200 iterations, median of 10 optimized samples; neutral against the paired baseline |
| `benchmark_gewyc_explain_report_udp_process_debug` | `35.959` | 100 iterations, median of 10 optimized samples from alternating binary A/B |
| `benchmark_gewyc_envelope_report_udp_process_debug` | `37.238` | 100 iterations, median of 10 optimized samples from alternating binary A/B |
| `benchmark_gewyc_lockfile_protocol_publish_package` | `3.013` | 100 iterations, unchanged path retained as the current same-host observation |
| `benchmark_protocol_registry_strict_scan` | `357.033` | 20 complete strict scans of 361 manifests; 10 alternating baseline/current pairs, paired baseline 451.082 ms |
| `benchmark_protocol_catalog_snapshot_batch_resolution` | `143.938` | 5 batches of 24 targets through request-local snapshots; same-run standalone-helper median was 3662.819 ms |
| `benchmark_gewylang_parse_lower_smtp_data_path` | `71.449` | 200 in-memory release compilations of 7,159 bytes, median of seven samples |
| `benchmark_gewylang_parse_lower_frontend_smtp_data_path` | `74.181` | Same workload with frontend projection, median of seven samples |
| `benchmark_gewylang_package_include_graph` | `751.322` | 500 frontend compilations of 24 modules and 64 dependencies; 10 alternating baseline/current pairs, paired baseline 889.015 ms |
| `benchmark_runtime_ingest_ordered_8192_facts` | `0.795` | 8,192 ordered facts, median of 10 optimized samples from alternating binary A/B |
| `benchmark_flow_reconstruction_8192_facts` | `119.015` | 50 reconstructions of 8,192 facts across 256 flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_runtime_flow_snapshots_8192_facts` | `129.556` | 50 session snapshots of 8,192 materialized facts across 256 flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_program_flow_reconstruction_8192_facts` | `72.931` | 10 reconstructions of 8,192 facts across 256 flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_reason_chain_reconstruction_8192_facts` | `76.548` | 10 reconstructions of 8,192 facts across 256 flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_runtime_export_missing_route_7936_facts` | `184.901` | 10 borrowed complete exports, 7,936 facts, 256 missing-route process flows, median of 10 optimized samples from alternating binary A/B |
| `benchmark_runtime_one_shot_export_missing_route_7936_facts` | `177.098` | 10 consuming one-shot exports from prebuilt sessions, 7,936 facts and 256 missing-route process flows each, median of 10 optimized samples from alternating binary A/B |

## Ubuntu Physical Host Scan-Report Check

Measurement notes:

- date: `2026-06-30`
- host: `kyuubiki-lab`, Ubuntu 24.04, Linux `6.17.0-35-generic`
- Rust/Cargo: `1.95.0`
- method: `bash scripts/perf/benchmark_summary.sh 3 <benchmark-filter>`
- value to compare first: `median`

These numbers are not interchangeable with the local developer-machine
baseline above. Use them as the current physical-host reference for scan-report
hot paths and for checking whether precomputed analysis is being reused.
They predate the `2026-08-24` per-report registry snapshot optimization and
must be refreshed on the next physical-host run before they are used as a
post-change regression floor.

| Benchmark | Median (ms) | Notes |
| --- | ---: | --- |
| `benchmark_analysis_snapshot_large_protocol_flow_export` | `1186.634` | 200 iterations, 256 flows, accumulator-local profile scoring |
| `benchmark_scan_report_html_large_protocol_flow_export` | `3790.273` | 10 iterations, 12 targets, recomputes analysis, compact scan-all flow details |
| `benchmark_scan_report_html_precomputed_analysis_large_protocol_flow_export` | `2999.616` | 10 iterations, 12 targets, reuses analysis, compact scan-all flow details |
| `benchmark_scan_report_json_large_protocol_flow_export` | `29426.387` | 40 iterations, 24 targets, recomputes analysis, compact scan-all flow details |
| `benchmark_scan_report_json_precomputed_analysis_large_protocol_flow_export` | `23378.290` | 40 iterations, 24 targets, reuses analysis, compact scan-all flow details |
| `benchmark_scan_report_text_large_protocol_flow_export` | `29153.123` | 40 iterations, 24 targets, recomputes analysis, compact scan-all flow details |
| `benchmark_scan_report_text_precomputed_analysis_large_protocol_flow_export` | `23219.876` | 40 iterations, 24 targets, reuses analysis, compact scan-all flow details |

Recommended workflow:

1. Make one focused optimization change.
2. Run the targeted benchmark with `scripts/perf/benchmark_summary.sh`.
3. Compare the new `median` against this table.
4. Only update this file when a new result is stable enough to be a useful team reference.

Suggested commands:

```bash
bash scripts/perf/benchmark_summary.sh 3 benchmark_analysis_snapshot_large_protocol_flow_export
bash scripts/perf/benchmark_summary.sh 3 benchmark_scan_report_
bash scripts/perf/benchmark_summary.sh 3 benchmark_findings_json_large_protocol_flow_export
bash scripts/perf/benchmark_summary.sh 3 benchmark_http_transactions_
bash scripts/perf/benchmark_summary.sh 3 benchmark_gewyc_
cargo test --release --locked -p gewyc benchmark_gewylang_ -- --ignored --nocapture --test-threads=1
cargo test --release --locked -p gewyc benchmark_protocol_ -- --ignored --nocapture --test-threads=1
bash scripts/perf/benchmark_summary.sh 3 benchmark_runtime_ingest_
bash scripts/perf/benchmark_summary.sh 3 benchmark_flow_reconstruction_
bash scripts/perf/benchmark_summary.sh 3 benchmark_runtime_flow_snapshots_
bash scripts/perf/benchmark_summary.sh 3 benchmark_program_flow_reconstruction_
bash scripts/perf/benchmark_summary.sh 3 benchmark_reason_chain_reconstruction_
bash scripts/perf/benchmark_summary.sh 3 benchmark_runtime_export_missing_route_
bash scripts/perf/benchmark_summary.sh 3 benchmark_runtime_one_shot_export_missing_route_
```

## Ubuntu Physical Host Remote Validation Baseline

Measurement notes:

- date: `2026-07-11`
- host: `kyuubiki-lab`, Ubuntu 24.04, Linux `6.17.0-35-generic`
- method: `cargo run --quiet --bin gewyvern_validate -- remote-linux-host-validation`
- admin-assisted eBPF attach: `GEWY_REMOTE_EBPF_ADMIN_USER` +
  `GEWY_REMOTE_EBPF_ADMIN_PASSWORD`; current validation keeps workspace and
  build ownership on the ordinary host alias identity
- result: package smoke, runtime smoke, and remote eBPF smoke all passed
- default-route device for tc smoke: `wlp3s0`
- mode: warm remote source cache, warm package cache, warm SSH control path

These numbers are the current end-to-end physical-host reference for the
native remote validation shelf. They are not a substitute for the benchmark
tables above; they answer a different question: whether the real Linux release
path is getting slower or less reliable as the 1.0 core hardens.

| Phase | Seconds | Notes |
| --- | ---: | --- |
| `remote_preflight` | `0.557` | Linux/x86_64 capability and command snapshot |
| `remote_workspace_create` | `0.102` | creates remote workspace roots |
| `workspace_sync` | `0.324` | sync-key probe and rsync cache decision |
| `remote_workspace_materialize` | `0.110` | requested workspace repointed at source cache |
| `remote_package_build` | `0.401` | cached package build wrapper |
| `remote_artifact_verify` | `0.120` | DEB/RPM discovery |
| `remote_package_smoke` | `0.264` | packaged install/runtime shell |
| `remote_runtime_smoke` | `0.698` | host-mode runtime validation |
| `remote_ebpf_smoke` | `1.414` | tracepoint + kprobe + tc attach evidence |
| `remote_ebpf_evidence_sync` | `0.496` | syncs remote eBPF shelf back locally |
| `remote_workspace_cleanup` | `0.114` | removes transient remote workspace |
| `total` | `4.599` | full remote validation wall-clock time |

A publication-hardening verification on `2026-07-18` forced an incremental
Linux release rebuild after changing the loader and package builder. It passed
DEB/RPM construction, strict manifest resolution, package smoke, TCP/UDP
runtime smoke, and all three admin-assisted eBPF attach probes in `22.110`
seconds. The dominant phase was `remote_package_build=18.267`; workspace sync
was `0.957` and eBPF attach was `0.827`. This is a rebuild-path observation,
not a replacement for the warm-cache baseline above.

After adding the Linux all-target compile proof, a second `2026-07-18` physical
run completed in `30.908` seconds. `remote_linux_target_check=8.232` compiled
the filtered workspace's Linux targets before the release build;
`remote_package_build=18.849` remained dominant. Package/runtime smoke and all
eBPF probes stayed green, confirming the extra compile shelf composes with the
full release path.

The completed root-integration-target run finished in `26.190` seconds after
syncing the full 1.6 MiB test shelf. Workspace sync was `2.454`; the incremental
Linux all-target check no longer appeared among the three slowest phases, while
`remote_package_build=18.638` remained dominant. This is the current stronger
compile-coverage observation.

### Identity-Isolated Full-Stack Recheck

On `2026-08-24`, the physical `gewyvern-lab` alias resolved to an Ubuntu
`x86_64` host running Linux `7.0.0-28-generic` with no detected virtualization.
The run used the ordinary key-backed SSH identity for preflight, shared caches,
builds, evidence synchronization, and cleanup. No admin credentials were
present; the root-owned fixed helper handled only attach/kprobe/tc. Ownership
fences before materialization and after evidence collection found zero foreign
UID/GID entries, and no transient remote-run directory remained.

| Phase | Seconds | Notes |
| --- | ---: | --- |
| `workspace_sync` | `0.110` | unchanged filtered snapshot, warm source cache |
| `remote_rust_quality` | `0.620` | locked all-target clippy shelf |
| `remote_package_build` | `0.504` | manifest-bound warm package artifacts |
| `remote_leserpent_control_plane_aot` | `39.696` | packaged control-plane NativeAOT proof |
| `remote_leserpent_language_pack_local_orchestra_aot` | `53.081` | packaged Local Orchestra and saved-daemon proof |
| `remote_ebpf_attach` | `0.563` | fixed-helper tracepoint, kprobe, and tc proof |
| `total` | `96.275` | full current remote validation transaction |

No timing budget warning fired. This recheck proves repeatability and identity
isolation, but it does not increase matrix breadth: retained evidence still
contains one independent physical host fingerprint and one kernel release. The
bounded, secret-free record is
`docs/fixtures/gewyvern_remote_linux_workspace_identity_physical_20260824.json`.

### 1.20.5 Linux Runtime Polish Recheck

On `2026-08-30`, the same physical Ubuntu `x86_64` shelf exercised the current
`1.20.0` source at the `1.20.5` closure slot. Rust `1.95.0` first exposed a
checked-division Clippy regression that local Rust `1.94.1` did not report. The
next run exposed stale fixed `1.1.0` / 30-key language-pack evidence after the
official pack had advanced to `1.2.0` / 42 keys. Both failures were closed with
regression coverage: score rounding now uses checked integer operations, and
the NativeAOT proof binds its exact expectations to the current catalog while
retaining stage-specific failure diagnostics.

The remote fixed helper was then upgraded from `1.16.0` to `1.20.0`. It remains
root-owned, protocol `1`, and restricted to the dedicated UID through the
command-limited sudoers rule; the ordinary account still cannot run generic
passwordless sudo. The final transaction passed all 19 build, NativeAOT,
package, runtime, ownership, and eBPF checks:

| Phase | Seconds | Notes |
| --- | ---: | --- |
| `workspace_sync` | `0.399` | changed source snapshot through the ordinary SSH identity |
| `remote_rust_quality` | `0.717` | Rust 1.95 locked all-target Clippy |
| `remote_package_build` | `0.543` | warm manifest-bound DEB/RPM artifacts |
| `remote_leserpent_control_plane_aot` | `40.758` | packaged control-plane NativeAOT proof |
| `remote_leserpent_language_pack_local_orchestra_aot` | `57.308` | catalog-bound local and saved-daemon proof |
| `remote_runtime_smoke` | `0.308` | TCP/UDP host-mode runtime proof |
| `remote_ebpf_attach` | `0.688` | fixed-helper tracepoint, kprobe, and tc proof |
| `total` | `101.767` | complete physical Linux transaction, no budget warning |

`--json-out` independently produced the final machine summary, and output-path
failures now return nonzero instead of silently dropping evidence. The run is
`validation_posture=full` and `linux_proof_complete=true`; its release signal
remains `coverage_incomplete` because this retained physical matrix still has
one host fingerprint and one kernel release. The bounded record is
`docs/fixtures/gewyvern_remote_linux_runtime_polish_20260830.json`.

### Ubuntu 22.04 VM Kernel Compatibility Recheck

Also on `2026-08-24`, the isolated `gewyvern-jammy` compatibility shelf ran the
same full transaction on Ubuntu 22.04, Linux `5.15.0-187-generic`, `x86_64`,
and KVM. Its first preflight rejected an installed `1.15.0` privileged helper
as incompatible with the current `1.16.0` package. After replacing only the
root-owned helper and root-only provisioner, the ordinary validation account
retained no unrestricted sudo and could invoke only `probe`, `run`, and
`cleanup` through the fixed sudoers contract.

| Phase | Seconds | Notes |
| --- | ---: | --- |
| `workspace_sync` | `0.106` | unchanged filtered snapshot, isolated VM cache |
| `remote_rust_quality` | `0.352` | locked all-target clippy shelf |
| `remote_package_build` | `0.452` | manifest-bound warm DEB/RPM artifacts |
| `remote_leserpent_control_plane_aot` | `44.565` | Linux-x64 control-plane NativeAOT proof |
| `remote_leserpent_language_pack_local_orchestra_aot` | `60.122` | Local Orchestra and saved-daemon NativeAOT proof |
| `remote_ebpf_attach` | `0.720` | fixed-helper tracepoint, kprobe, and tc proof |
| `total` | `107.865` | full VM compatibility transaction |

All 19 checks passed without a timing warning. The result is deliberately
reported as `compatibility_only`: its matrix has `release_eligible=false`, so
the additional `5.15` kernel evidence cannot satisfy or inflate the physical
host release gate. The bounded, secret-free record is
`docs/fixtures/gewyvern_remote_linux_vm_kernel_compatibility_20260824.json`.

### Ubuntu 22.04 HWE Package And Reboot Compatibility

Later on `2026-08-24`, the same isolated VM exercised a stateful deployment
lifecycle rather than another cache-only rerun. A native `1.16.0-1` DEB was
built from the validated release binaries, byte-compared with its payload,
installed, and verified with `dpkg -V`. The VM then rebooted from Linux
`5.15.0-187-generic` to `5.15.0-190-generic`, passed the packaged helper's
attach/kprobe/tc cycle, installed the official Jammy HWE meta-package, and
rebooted again into `6.8.0-138-generic`. Both 5.15 kernels remain available as
GRUB fallback entries.

The package lifecycle also exposed and fixed builder-umask-dependent payload
modes. The final archive contains 453 `0755` directories, exactly five `0755`
command entry points, and 1,569 `0644` shared files; it contains no symlink,
special, set-id, group/world-writable, or accidentally executable data entry.
After both reboots, the helper configuration remained root-owned, the sudoers
rule remained `0440`, and the ordinary account still had access only to
`probe`, `run`, and `cleanup`.

| Phase | Seconds | Notes |
| --- | ---: | --- |
| `workspace_sync` | `0.730` | changed compiler and packaging snapshot |
| `remote_rust_quality` | `7.272` | locked all-target clippy shelf |
| `remote_package_build` | `28.539` | `22.252` second release relink plus package assembly |
| `remote_leserpent_control_plane_aot` | `53.577` | Linux-x64 control-plane NativeAOT proof |
| `remote_leserpent_language_pack_local_orchestra_aot` | `63.720` | Local Orchestra and saved-daemon NativeAOT proof |
| `remote_ebpf_attach` | `0.756` | HWE tracepoint, kprobe, and tc proof |
| `total` | `159.755` | full HWE VM compatibility transaction |

All 19 checks passed. The package phase exceeded the `20s` warm-cache budget
because this run intentionally relinked changed Rust binaries, so its signal is
`watch`; that is a performance follow-up, not a functional failure. VM history
now contains one KVM host with successful `5.15` and `6.8` kernels, while
`release_eligible=false` and the physical matrix remains exactly one host and
one kernel. The bounded record is
`docs/fixtures/gewyvern_remote_linux_vm_hwe_compatibility_20260824.json`.

The synchronized evidence for this baseline lives under:

- `target/validation/remote-linux-host-validation/`
- `target/validation/remote-linux-host-validation/remote-ebpf/`

Suggested comparison workflow:

1. Rerun `remote-linux-host-validation` after a core Linux/eBPF change.
2. Compare `total` first, then `workspace_sync`, `remote_runtime_smoke`, and
   `remote_ebpf_smoke`.
3. If `remote_ebpf_smoke` regresses, inspect `remote-ebpf/*/environment.txt`,
   `run.log`, and `netdev.txt` before blaming the loader itself.
4. Check `remote-ebpf-history.jsonl` or `remote-ebpf-latest.json` to see
   whether the regression is a one-off or part of a recent pattern.
5. Use `remote-ebpf-recent.txt` or `remote-ebpf-status-summary.json` when you
   want the recent pattern without manually slicing the raw JSONL file.

Current soft warning budgets reflected by the CLI/JSON remote summary:

- `total <= 45s`
- `workspace_sync <= 8s`
- `remote_package_build <= 20s`
- `remote_package_smoke <= 2s`
- `remote_runtime_smoke <= 3s`
- `remote_ebpf_smoke <= 10s`
- `remote_ebpf_evidence_sync <= 5s`

### Leserpent content-addressed control bundle

On `2026-08-30`, the trusted Ubuntu `x86_64` builder running Linux
`7.0.0-28-generic` packaged the finalized Linux control bundle with warm
compiler caches:

```bash
cargo dev package control
```

| Stage | Seconds | Notes |
| --- | ---: | --- |
| `control-native-payloads` | `0.231` | one locked Cargo invocation for bridge and daemon |
| `control-aot-restore` | `1.122` | locked `linux-x64` graph |
| parallel preparation wall time | `1.122` | restore and Rust build overlap |
| `control-aot-publish` | `43.465` | stripped NativeAOT code generation, no repeated Rust payload build |
| total package workflow | `44.719` | includes single-pass manifest/hash validation and atomic publication |

The follow-up physical Linux bundle smoke passed exact inventory and checksum
verification, pre-mutation tamper rejection, content-addressed upgrade
identity, immutable staged install, transactional systemd-unit rollback,
injected half-upgrade recovery, explicit rollback, live compatibility bridge
request, and NativeAOT health. Its synchronized bounded record is
`target/validation/leserpent-linux-bundle-smoke/latest.json`. The current
warm-path bottleneck is NativeAOT code generation; restore, Rust payload
construction, and bundle hashing no longer dominate this workflow.

### 1.20.6 Deployment Recovery Recheck

On `2026-08-30`, the same physical Ubuntu `x86_64` host and Linux
`7.0.0-28-generic` kernel rebuilt the control bundle after target-level
installer serialization was added:

| Stage | Seconds | Notes |
| --- | ---: | --- |
| `control-native-payloads` | `0.187` | one locked warm Cargo invocation |
| `control-aot-restore` | `1.076` | locked `linux-x64` graph |
| `control-aot-publish` | `42.963` | stripped NativeAOT code generation |
| total package workflow | `44.172` | includes manifest validation and atomic publication |

The resulting bundle identity is
`9aff455f99a0cbe1325e1bb87cbf0a94ea03ede774a87c1087f41dbabe9b28b9`.
Its 22-check smoke proved that a staged installer waits on the destination
before bundle validation, rejects symbolic-link staging roots, and still passes
failed-upgrade restoration, explicit rollback, external state/configuration
preservation, compatibility bridge execution, and live rolled-back NativeAOT
health. Native reverse-deployment regressions also passed 16 daemon installer,
12 bootstrap adapter, and two Gewyvern installer vertical tests. The retained
cross-platform record is
`docs/fixtures/leserpent_deployment_recovery_20260830.json`.

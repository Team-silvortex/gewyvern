# Read Saved Redis RESP2 Evidence

Which frame was an error? Did an array contain errors? Which replies can
be tied to a timed command? Use one saved JSON report from
[`capture-redis-resp`](live-redis-resp.md), with or without `--request-timing`.
This native reader does not open a socket, start a collector, load runtime
configuration or write state. You do not need Redis, Linux or BPF privileges.

## Try It Offline

From the checkout with a current build on your path:

```sh
gewyvern evidence redis --report docs/fixtures/redis-evidence-pipeline-synthetic.json
gewyvern evidence redis --report docs/fixtures/redis-evidence-timing-synthetic.json --json
```

**Count frames, not commands.** In the [pipeline example](fixtures/redis-evidence-pipeline-synthetic.json)
one segment completes ten top-level frames. At zero-based index 1 the
17-byte bulk is **not** an error. Index 2 is an error. Index 5 is one
array with three direct elements and two error frames inside it. Index 9
is still a simple string. The reader never searches a value for `-ERR`.
It cannot recover the value, identify which array element failed or tell
whether a bulk was text or binary. Empty and null bulks are distinct,
as are empty and null arrays.

**Check associations separately.** In the [timing example](fixtures/redis-evidence-timing-synthetic.json)
connection 0 has eight isolated requests. Its third reply is a timed GET
error. Connection 1 has three replies, including another error, but no
safe pairing (`request_not_isolated`). There are **two** top-level errors
and **one** measured error. Omit `--json` for a quick comparison:

```text
connections[0].replies[2]: top_level errors=1; GET 750 ns
connections[1].replies[1]: top_level errors=1; request uncorrelated
GET: samples=3, errors=1; ns P50 500 / P95 750 / P99 750
```

Do not assign the second error to a command
from another connection or by FIFO position.

`timing_summary.elapsed_ns` covers just the eight measured exchanges.
Nearest rank uses the one-based position `ceil(p * N / 100)` in ascending
order, including real zeroes and timed errors. P50 is 300 ns (rank 4);
P95 and P99 are 8200 ns. The slowest is BLPOP at
`connections[0].replies[4]`. These are synthetic intervals, not benchmarks.
An observed interval runs from the request hook to complete reply framing,
not just Redis execution or the time to the application's last read.

## Compare Client Completions

Use `redis_resp2_request_timing` for a [client comparison](cli-recipes.md#compare-client-completions).
Count one isolated command/reply pair, including a timed error. A saved
`redis_resp2_reply_frames` report has no command associations (exit 2).

```sh
gewyvern evidence redis --report docs/fixtures/redis-evidence-timing-synthetic.json --client-completed 8 --json
```

Here `completion_check` reports **8 vs 8**, but the comparison exits **3**.
Three replies on connection 1 lack a safe pairing. Without the option,
the same report exits 0: the replies themselves are observable. Neither
case changes `incomplete: false`. For an association gap, look at
`timing_summary.unavailable_connection_indexes`, not just capture counters.
With the [loss example](fixtures/redis-evidence-loss-synthetic.json), all
11 replies are unpaired. Comparing against zero cannot clear that gap.

## Read Gaps

Both examples below intentionally return **exit 3**. Read stdout anyway.

```sh
gewyvern evidence redis --report docs/fixtures/redis-evidence-partial-synthetic.json --json
gewyvern evidence redis --report docs/fixtures/redis-evidence-loss-synthetic.json --json
```

| Source | What is still supported |
| --- | --- |
| [Partial](fixtures/redis-evidence-partial-synthetic.json) | Socket 0 has a partial frame: no prefix survives. Socket 1 retains two complete replies but no timing (`unmatched_frames`). Socket 2 retains one 50 ns PING. Neither gap proves a timeout. |
| [Global loss](fixtures/redis-evidence-loss-synthetic.json) | A missing cookie invalidates timing on **both** sockets. Eleven replies remain. No samples, no slowest request, no percentiles. |

## Machine Contract

`--json` emits `redis_evidence` v1. Use `source_kind` to distinguish
`redis_resp2_reply_frames` (ingress) from `redis_resp2_request_timing`
(bidirectional). Only the latter emits `timing_summary` and per-row
`timing`. Neither mode is a RESP3, TLS or general request decoder.

- `observations[i].replies[j]` preserves source order, not a global timeline.
  `reply_index` is local to the socket. `error_examples` locates the first
  32 affected top-level frames. The full counts are in `replies.errors`
  and `replies.array_error_frames`; missing historical array counters
  make the latter null, not zero. Bulk lengths count only top-level bulks.
- `batched_connection_indexes` and `max_replies_per_segment` describe
  completed frames on accepted rows. Batching alone does not prove
  pipelining. Unsolicited arrays can also appear.
- A `request` appears only with a complete measured sample list for that
  socket: at most eight serial AUTH, GET, PING, BLPOP or BRPOP exchanges.
  The command must fit the frame type and every index must match. A
  claimed serial pairing of two replies completed in one segment is
  inconsistent. No timings are reconstructed from a reply list.
- `timing_summary.by_command` groups measured exchanges only. Ties for
  slowest use the first source position. Missing measurements are not
  zeroes: inspect `unavailable_by_reason` and `uncorrelated_replies`.
  `gap_connection_indexes` identifies socket-level capture gaps, not
  global counters or all timing exclusions.

| Exit | Meaning |
| --- | --- |
| 0 | `observed`: framed replies without detected gaps. Error frames and intentionally unavailable timings are not capture faults. |
| 3 | `gaps` or `no_observations`: check `completion_check` if requested, then timing exclusions, counters, outcomes and array counts. |
| 2 | Invalid options, unreadable input or inconsistent report. With `--json`, stdout is empty and stderr contains one machine error. |

Input codes: `evidence_redis_options_invalid`, `evidence_redis_read_failed`,
`evidence_redis_report_invalid`. Use a regular, non-symlink UTF-8 file of at
most 2 MiB. The reader checks the original limits: 64 sockets per direction,
32 replies per socket, 16 MiB per bulk and 128 direct elements per array.
A bidirectional report can contain up to 128 one-sided rows. The reader
checks the minimum wire bytes and parser steps **in reply order**, including
whether the reported peak batch can occur. Only the first completion in a
segment can carry over. For example, with two segments and a peak of one,
a 65,486-byte bulk plus its 10 framing bytes cannot finish in the first
segment (65,495-byte ceiling). A null reply can precede that bulk but cannot
follow it in the same two-segment window.
These are lower bounds, not a reconstruction of segment boundaries.

The output includes the scope path's SHA-256 for comparison, the remote
port, counts, shapes and any measured command classes and durations.
It does not repeat paths, cookies, local ports, arguments, values or
error text. A scope hash is not a session identifier or proof of origin.
The four examples are synthetic reports, not new live capture trials.

## Maintaining the serial rules

[`serial.gewy`](../src/evidence/redis/serial.gewy) defines the offline
command/reply matrix, unavailable timing reasons and top-level counters.
For example, `BLPOP` with an array needs exactly two elements and an
explicit zero error count. A missing count is not `clean`. An error reply
can be a valid association without making the command successful.

The [declarations](gewylang-contract.md#generated-rust-bindings) preserve
exact uppercase command names. A [compiled projection](gewylang-contract.md#compiled-guard-dispatch)
applies both `count.extra` slots to the reply bank in order. Neither may
increment `bulk_bytes`.

The [host](../src/evidence/redis/timing.rs) validates the whole socket before
projecting any request. Unlike SMTP, every witness must advance the
[ordered prefix](../src/evidence/framed/ordered.rs) by **one**. No skipped
index, batched completion or overflowing duration is admissible. Ingress
rows never enter that path. The read-only `summary` rules count shapes even
when there is no timing. Byte sums, error positions and nearest-rank
statistics stay in Rust.

The [embedded policy](gewylang-contract.md#saved-evidence-host) is not
supplied by the file and does not program the live observer. The
[parity tests](../src/evidence/redis/policy/tests.rs) compare its decisions
against the producer and check that a rule change reaches the reader.

## Reproduce the Checks

```sh
cargo dev test evidence redis
cargo test --locked -p gewyvern --test redis_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd redis_evidence
cargo test --locked -p gewyvern --lib live_capture::resp2::memory::
```

On macOS and Linux the last check uses `cc` to run the production parser
on synthetic bytes in memory, including NUL, invalid UTF-8 and embedded
CRLF. It checks every split point. Linux also exercises the report
renderers with `cargo test --locked -p gewyvern --lib live_capture::linux::redis_resp::`.
Neither test attaches BPF or measures a Redis server.

For a local reading-cost sample, run:

```sh
cargo test --release --locked -p gewyvern --test redis_evidence_tdd capacity::saved_window_profile -- --exact --ignored --nocapture
```

This times diagnosis of JSON already in memory, not disk I/O or CLI
startup. It compares 2,048 one-byte and 2,048 maximum-size bulk
**descriptors**, then 512 timed exchanges. The large case declares 32 GiB
in total without constructing those values. It has no CI time threshold.

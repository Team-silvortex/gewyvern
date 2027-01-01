# Read Saved Memcached Evidence

Available since Gewyvern 2.9.1.

Use this to ask **which replies arrived, which ones were errors, and which
requests can actually be linked?** It reads one local JSON file. There is
no cache connection, live attachment, request replay or runtime state write.

## Try It Offline

From a build of this checkout, run these examples at the repository root:

```sh
gewyvern evidence memcached --report docs/fixtures/memcached-evidence-backend-synthetic.json
gewyvern evidence memcached --report docs/fixtures/memcached-evidence-pipeline-synthetic.json --json
gewyvern evidence memcached --report docs/fixtures/memcached-evidence-multiget-synthetic.json
```

Choose **one** source. Both are version 1, for the classic binary protocol.
They are not interchangeable.

| Source | What it establishes |
| --- | --- |
| [`memcached_binary_replies`](fixtures/memcached-evidence-backend-synthetic.json) | A saved [`capture-memcached`](live-memcached.md) report. Reply order and status per socket, framing gaps and peak wire frames per segment. No client requests or opaque IDs. |
| [`memcached_binary_exchange_trace`](fixtures/memcached-evidence-pipeline-synthetic.json) | A separate, ordered, sanitized client trace. Only this source supports request runs, tag associations and quiet requests with no observed reply before a boundary. The live collector does **not** produce it. |

In the pipeline example, 10 requests have 8 replies. The error at
`connections[0].events[8]` belongs to ADDQ at index 2, not to an earlier
silent SETQ. The client saw a successful NOOP at 9. That bounds two
unanswered quiet requests at 0 and 3; it proves neither a write nor a miss.
The DELETEQ error at 15 and the GET miss at 16 both have status 1 but
only the former counts as an error.

## Compare Client Completions

Use an ordered `memcached_binary_exchange_trace` and count **uniquely
paired replies**, not commands sent. Include misses, errors, quiet commands
that actually replied, and NOOP. A complete STAT series counts once, not
once per entry. A reply with no unique owner contributes nothing.

```sh
gewyvern evidence memcached --report docs/fixtures/memcached-evidence-pipeline-synthetic.json --client-completed 8
gewyvern evidence memcached --report docs/fixtures/memcached-evidence-unresolved-synthetic.json --client-completed 1 --json
```

The first agrees (exit 0). The two `quiet_without_reply` entries are
bounded by a matched reply, not completions or evidence of capture loss.
Before the boundary they are pending. Supplying 10 instead of 8 gives
`client_higher` by 2, not two lost packets. The second agrees on one pair
but exits 3: the ambiguous and unmatched replies remain unresolved.

A replies-only capture rejects the [comparison](cli-recipes.md#compare-client-completions)
(exit 2). Read it without the flag to inspect `incomplete`, TCP counters and
affected connections. A counter alone cannot identify a missing request.

## Client Trace

Each connection is a separate ordered sequence. Assign a local unsigned
32-bit `tag` by consistently remapping the binary header's opaque field on
both sides, preserving equality and collisions. Do not synthesize tags by
zipping requests and replies, or put raw opaque or CAS fields in this file.

```json
{
  "schema_version": 1,
  "kind": "memcached_binary_exchange_trace",
  "connections": [{
    "events": [
      {"type":"request","operation":"setq","tag":1},
      {"type":"request","operation":"addq","tag":2},
      {"type":"request","operation":"noop","tag":3},
      {"type":"reply","operation":"addq","tag":2,"status":2},
      {"type":"reply","operation":"noop","tag":3,"status":0}
    ]
  }]
}
```

Use the lowercase [supported operation names](live-memcached.md).
A request has only `type`, `operation` and `tag`. A reply also requires
the unsigned 16-bit `status`. The reader derives `result`; do not supply
it in a trace. In a saved capture, the exported `result` is required and
must agree with the operation and status.

| Reply | Additional fields |
| --- | --- |
| Successful GET, GETQ, GAT or GATQ | `value_bytes`, including zero. |
| Successful GETK or GETKQ | `key_bytes` (1..250) and `value_bytes`. Key, value and four flag bytes together must fit 16 MiB for a keyed hit; the same bound applies without a key for other hits. |
| Completed STAT | `entries` (0..4096) for the whole series, not one event per named frame. |
| Other successes, explicit misses and errors | None. No lengths, payloads or error text. |

## Associations

All indexes are **zero-based within the supplied file**. An event index
always refers to the original connection's `events`, not to a filtered list.

- A reply needs one outstanding request on this connection with the same
  tag **and** operation. Different tags may reply out of order. A tag can
  be [reused after a reply](fixtures/memcached-evidence-reuse-synthetic.json).
- Overlapping requests with the same pair are ambiguous. Neither the next
  reply nor a matching count resolves the collision. That pair stays
  ambiguous for this connection. An orphan, duplicate or wrong-operation
  reply cannot consume another request. Errors remain visible even if
  request ownership is unknown.
- A matched status-zero NOOP bounds earlier quiet requests, **not** requests
  sent after the NOOP while its reply was in flight. A matched GET or GETK
  hit or miss bounds only a [consecutive multi-get prefix](fixtures/memcached-evidence-multiget-synthetic.json)
  of GETQ / GETKQ immediately preceding that request. A failed NOOP, a
  different operation, an unpaired reply or the end of the file is not a
  boundary. QUITQ requires an explicit reply to pair; silence is not EOF.
- A quiet request with no reply by such a boundary is `quiet_without_reply`.
  Its `boundary` identifies the marker operation and both marker indexes.
  There is no `reply_index`, inferred success or inferred miss. A later
  reply cannot fill this slot. A new request may reuse the tag after the
  marker; the trace must preserve order and distinguish request generations
  when available. Missing data cannot establish what the server did.

These rules use the [binary protocol's opaque and quiet conventions](https://docs.memcached.org/protocols/binary/).
They assume the supplied trace order and tags are faithful. The reader
does not authenticate a trace or join different inputs.

## Reading the Result

`--json` emits `memcached_evidence` v1. The text view limits examples;
use JSON for all connections, errors and positions.

- `totals` counts explicit replies by operation, hits, empty hits, misses,
  STAT entries, quiet replies and errors by numeric status. Status 1 is
  a miss on a read and `not_found` elsewhere. Unknown error codes survive.
  For an error, `next_success_index` identifies the next status-zero reply
  on that connection, not a retry or proof that a mutation took effect.
- `observations[i].replies` includes reply metadata and `event_index`.
  A `request_index` exists only for a unique trace match. For a capture,
  `max_replies_per_segment` counts completed **wire frames**, not requests.
  A single STAT series can account for many frames. Faulted rows expose
  no earlier events. A framed socket without replies proves no operation.
- Only traces contain `exchange_summary` and per-connection `exchange`.
  `pipelines` lists runs of at least two consecutive request events, not
  TCP segments or measured concurrency. Requests are `replied`,
  `quiet_without_reply`, `pending` or `ambiguous`. Check
  `unmatched_reply_indexes` and `ambiguous_reply_indexes` before attribution.

| Exit | Meaning |
| --- | --- |
| 0 | Observations without reported gaps. Includes explicit error replies. |
| 3 | Usable report on stdout: [capture gaps](fixtures/memcached-evidence-gaps-synthetic.json), [unresolved trace](fixtures/memcached-evidence-unresolved-synthetic.json), count mismatch or no observations. Not proof of a timeout. |
| 2 | No report. With `--json`, stderr contains one machine error: `evidence_memcached_options_invalid`, `evidence_memcached_read_failed` or `evidence_memcached_report_invalid`. |

Use a regular, non-symlink UTF-8 file of at most 2 MiB. Both inputs allow
64 connections. Per connection: up to 32 captured events or 256 ordered
trace events. Capture loss counters, connection outcomes and `incomplete`
must agree. Output omits tags, socket cookies, client ports, cgroup paths,
keys, values, flags, CAS, stat contents and error bodies. Keep inputs private.

## Maintaining the binary rules

[`binary.gewy`](../src/evidence/memcached/binary.gewy) separates reply
classification (`status`) from ownership (`identity`, `request` and `reply`).
The [host](../src/evidence/memcached/exchange.rs) asks for the scope once
per connection. The [generated index](gewylang-contract.md#generated-indexes)
projects `operation_tag` to the tag and operation code for requests, replies
and delayed fences alike. The alternate `tag` scope broadens collision detection,
not reply eligibility: the opcode must still match. A capture without requests
runs only the status rules.

The [declarations](gewylang-contract.md#generated-rust-bindings) generate
the two counter banks and fence decisions. The last fact, `operation.host`,
binds to the existing operation variants [at build time](gewylang-contract.md#compiled-guard-dispatch).
There is no second opcode list. Status counters do not apply exchange tallies.

- `bind: :replace` installs a fresh request. On overlap, `taint` also
  marks the unresolved prior owner ambiguous. A recorded reply or boundary
  is final. `release` frees its key; `keep` retains it without a second witness.
  An unmatched or ambiguous NOOP cannot establish a fence.
- `prefix` advances the [ordered cursor](../src/evidence/framed/ordered.rs)
  through the **request** position. It cannot move backwards.
- `run` inspects the contiguous suffix before a marker without consuming
  the rest of the prefix. In `finish`, an already answered GETQ can still
  be a run member, but only a pending request can acquire a boundary.
  The [live slot](gewylang-contract.md#transaction-lifecycle) must still
  refer to that exact request, not a later reuse of the same tag and operation.
- `summary` counts the final states after tag collisions and boundaries
  have settled. `quiet_without_reply` never produces a synthetic reply.

The [embedded policy](gewylang-contract.md#saved-evidence-host) cannot
change field validation, wire labels or the collector. The
[policy tests](../src/evidence/memcached/policy/tests.rs) change selectors
in memory and check both the saved-capture and trace projections.

## Reproduce

```sh
cargo dev test evidence memcached
cargo test --locked -p gewyvern --test memcached_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd memcached_evidence
cargo test --locked -p gewyvern --lib live_capture::memcached
```

The [archive tests](../tests/memcached_evidence_tdd/field.rs) project
retained fields from earlier Linux records, with synthetic identities and
missing segment metadata supplied by the test. The 53-request case uses
the separate client sequence and verified reply IDs. These are offline
checks, not reconstructed raw reports, live capture or new server trials.

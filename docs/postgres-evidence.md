# Read Saved PostgreSQL Evidence

After an error, **did the protocol reach a response boundary, and was the
transaction still failed?** These are separate questions. From the checkout
with a current native build on your path, try:

```sh
gewyvern evidence postgres --report docs/fixtures/postgres-evidence-backend-synthetic.json
gewyvern evidence postgres --report docs/fixtures/postgres-evidence-recovery-synthetic.json --json
```

This command consumes a regular, non-symlink UTF-8 JSON file up to 2 MiB.
No database, network connection, BPF, runtime configuration or state
directory is required. It does not replay SQL. All examples here are
synthetic.

## Pick the Right Input

| Input `kind` (schema version 1) | What the reader can associate |
| --- | --- |
| [`postgres_v3_backend_events`](fixtures/postgres-evidence-backend-synthetic.json) | A saved [`capture-postgres`](live-postgres.md) report. Locate SQLSTATE buckets, DataRows, notifications and successive ReadyForQuery states on each socket. **No** frontend operations, Sync counts or statement identities. |
| [`postgres_v3_exchange_trace`](fixtures/postgres-evidence-extended-synthetic.json) | A separate, ordered, content-free trace from a client adapter or a synthetic fixture. Check frontend operations against backend replies, including pipelined groups. **Not** an output of `capture-postgres`. |

Do not rename a capture, insert guessed Sync tags, or merge independently
ordered streams by port. The current Linux backend observer withholds
unsupported extended messages; the reader cannot restore them. Neither
input is a packet dump, SQL log or raw client trace.

## Compare Client Completions

Use an ordered `postgres_v3_exchange_trace` and count **cycles closed
by ReadyForQuery**. Do not count startup Ready, individual statements,
Sync sends, or commits. A closing Ready(E) counts even though the
transaction is still failed. A backend-only report cannot establish
this pairing and rejects the [comparison](cli-recipes.md#compare-client-completions) (exit 2).

```sh
gewyvern evidence postgres --report docs/fixtures/postgres-evidence-recovery-synthetic.json --client-completed 7 --json
gewyvern evidence postgres --report docs/fixtures/postgres-evidence-pending-synthetic.json --client-completed 1
```

The recovery trace has nine Ready messages, **seven** closed cycles
and two startup boundaries (exit 0). The pending trace has one closed
cycle and two open ones: one error lacks Sync, the other awaits Ready.
Those are still gaps (exit 3), not evidence of timeouts or capture loss.

## Follow a Failure

The [recovery example](fixtures/postgres-evidence-recovery-synthetic.json)
has two connections. Event and operation indexes are zero-based and local to
one connection. In `observations[0]` the client sent two groups before
seeing the first error:

| Evidence | What follows |
| --- | --- |
| `Sync@6`, `Sync@8`, then `22012` at event 11 | The outstanding Execute in cycle 0 received an error. The two later operations before the first Sync have no replies. |
| `Ready(E)@13` | The response boundary for Sync 6 is present. Two operations are **inferred** skipped by protocol order, not observed executing. The transaction remains failed. |
| `25P02` at 14 and `Ready(E)@15` | These belong to cycle 1, not the earlier error. Both Ready events describe one continuous observed failed interval. |
| `Ready(T)@18` then `Ready(I)@26` | The first exit from the failed state is at 18. The connection is in a transaction then, and idle at 26. These states do not name the SQL that caused the change. |

On the second connection, Execute completes before the error at event 6.
The error falls in the Sync slot. The next group still receives its own
completion and Ready. Count Sync/Ready pairs, not CommandComplete messages.
See PostgreSQL's [message flow](https://www.postgresql.org/docs/16/protocol-flow.html)
and [wire message formats](https://www.postgresql.org/docs/16/protocol-message-formats.html).

The [extended example](fixtures/postgres-evidence-extended-synthetic.json)
shows statement and portal descriptions and two Execute operations.
PortalSuspended ends one Execute, not the cycle. Each Execute has one row;
without names the trace cannot establish portal identity.

The [pending example](fixtures/postgres-evidence-pending-synthetic.json)
ends two sockets at different points. One error has no observed Sync,
the other has a Sync but no Ready. Both groups remain open. The
[gaps example](fixtures/postgres-evidence-gaps-synthetic.json) is a backend
report with two withheld streams, one error still waiting for the next
Ready, and one independent complete result. Both files return **exit 3**
with usable output. Neither proves a timeout.

## Exchange Trace Format

Export **only** the following message tags at the application boundary.
For each connection preserve the full order **across directions** starting
at a known ReadyForQuery. The first state can be `I`, `T` or `E`.
A trace may end early. Do not use a trace with internal omissions,
ambiguous ordering, unsupported operations or connection reuse hidden by
a pool. The reader can reject contradictory tags, not detect every omission.

```json
{
  "schema_version": 1,
  "kind": "postgres_v3_exchange_trace",
  "connections": [
    {
      "events": [
        {"type": "ready", "state": "T"},
        {"type": "parse"},
        {"type": "bind"},
        {"type": "execute"},
        {"type": "sync"},
        {"type": "parse_complete"},
        {"type": "bind_complete"},
        {"type": "error_response", "sqlstate_bucket": "22012"},
        {"type": "ready", "state": "E"}
      ]
    }
  ]
}
```

Every event is an object. Use only `type` except for `ready` (required
`state`) and `error_response` (required `sqlstate_bucket`; optional
`phase` must be `after_first_ready`). Use the same
[SQLSTATE allowlist](live-postgres.md) as the observer; map all other
codes to `other` at the source. Never include SQL, parameter values, row
contents, statement or portal names, error text or notification payloads.

| Frontend `type` | Corresponding backend tags in this subset |
| --- | --- |
| `parse`, `bind`, `close` | `parse_complete`, `bind_complete`, `close_complete`, respectively |
| `describe_statement` | `parameter_description`, then `row_description` or `no_data` |
| `describe_portal` | `row_description` or `no_data` |
| `execute` | Zero or more `data_row`, then `command_complete` or `portal_suspended`; an empty command instead returns `empty_query_response` |
| `flush` | No dedicated response and no recovery boundary |
| `sync` | One `ready`; a Sync-stage error can precede it |
| `query` | Simple query: potentially multiple results ending in `command_complete`, or an empty response, then one `ready`; no Sync required |

An `error_response` can replace an operation's normal response.
In a simple query, `empty_query_response` ends the entire result sequence:
the next synchronous event must be `ready`. After `command_complete` another
statement may still fail. In extended mode an empty Execute can still be
followed by an error at Sync.
`notification_response`, `notice_response` and `parameter_status` do not
advance the response queue. Do not include authentication, COPY, replication,
function-call or shutdown exchanges. Each trace admits at most 64
connections and 256 events per connection. Native reports retain the
observer's own limit of 32 events per socket.

## Machine Contract

`--json` emits `postgres_evidence` v1. Check `source_kind` first.
Only a backend report carries `scope_sha256`, `remote_tcp_port`,
`incomplete` and capture `counters`. The hash is not a run identifier.
Raw scope paths, cookies and client ports are not repeated.

- `observations[i].events[j]` is the source position. `errors` links each
  bucket to its preceding and following Ready when available. Startup
  errors do not claim query recovery. The counts in `totals.transitions`
  never cross a connection boundary.
- `failed_intervals` groups adjacent failed Ready states. A null `left_at`
  means no later nonfailed Ready was observed. A sample starting at `E`
  need not include the original failure.
- Only traces have `exchange_summary` and per-connection `cycles`.
  `error_stage` is assigned from the expected reply position, not SQL
  attribution. A queued group's `previous_ready` can be null. An
  `unanswered_after_error` operation becomes `inferred_skipped` only
  once its group's Ready is seen. There is no invented completion index.

| Exit | Meaning |
| --- | --- |
| 0 | `observed`: evidence without a detected gap. An error or a failed transaction is still an observation. |
| 3 | `gaps` or `no_observations`: check `completion_check` if requested, then `gap_connection_indexes`, open groups and global counters. A complete frame may still lack its next Ready. |
| 2 | Invalid options, unreadable input or inconsistent evidence. With `--json`, stdout stays empty and stderr contains a single machine error. |

The input codes are `evidence_postgres_options_invalid`,
`evidence_postgres_read_failed` and `evidence_postgres_report_invalid`.

## Reproduce the Checks

```sh
cargo test --locked -p gewyvern --test postgres_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd postgres_evidence
cargo test --locked -p gewyvern --lib live_capture::postgres::memory::
```

The first suite checks every prefix of the three synthetic traces and
projects retained observations from [prior field summaries](live-postgres.md)
into synthetic test envelopes. It does not treat a summary as a raw report
or infer a transaction history from an error list. The CLI suite runs the
JSON example above, including a check with the only error on socket 64.

On macOS and Linux the memory test runs the production backend parser's
step function with `cc` on synthetic bytes, not a database. On Linux,
`cargo test --locked -p gewyvern --lib live_capture::linux::postgres::`
also checks map rendering and withheld event lists. No BPF load or
database connection is part of these checks. For the separate in-memory
timing sample see the [performance baseline](performance-baselines.md#saved-postgresql-reader).

## Maintaining the cycle rules

[cycle.gewy](../src/evidence/postgres/cycle.gewy) defines the offline decisions.
An extended cycle can fail before Sync, after Sync or with a corresponding
ReadyForQuery. Only the last case permits an inferred skipped tail. Simple
queries do not count toward Sync recovery. The Rust FIFO validates message
order and retains the original operation and ReadyForQuery indexes.

Use `cargo dev check evidence postgres` to preflight the rules and
`cargo dev test evidence postgres` for the [Rust bindings](../src/evidence/postgres/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test postgres_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.

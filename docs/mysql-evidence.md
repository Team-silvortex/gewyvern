# Diagnose Saved MySQL Classic Evidence

Use these commands from the repository root with a built `gewyvern` on
your path. No daemon, database, credentials, privileges or active capture
are required. Input is **one** regular, non-symlink UTF-8 JSON file up to
2 MiB. The command does not load runtime configuration or write state.

```sh
gewyvern evidence mysql --report docs/fixtures/mysql-evidence-backend-synthetic.json
gewyvern evidence mysql --report docs/fixtures/mysql-evidence-multiple-synthetic.json
gewyvern evidence mysql --report docs/fixtures/mysql-evidence-recovery-synthetic.json --json
```

## Start With the Source

| v1 input | What can be established |
| --- | --- |
| [`mysql_classic_single_column`](fixtures/mysql-evidence-backend-synthetic.json) | A saved [`capture-mysql`](live-mysql.md) report. Read the ordered greeting, authentication or command errors, command OKs, single-column text row lengths and result ends on each socket. No requests, statement identity, multi-result grouping or status flags. |
| [`mysql_classic_exchange_trace`](fixtures/mysql-evidence-prepared-synthetic.json) | A **separate** client-supplied sequence of sanitized tags in command and reply order. Correlate prepared handles, text or binary results, errors and selected transaction status bits on each connection. This is **not** produced by `capture-mysql`. |

Do not convert a backend report to a trace by guessing commands. Two
consecutive `result_end` events do not establish one multi-result query.
An error with errno 1045 and bucket `28000` during a command is not a
login denial. A row length of `null` is SQL NULL; zero is an empty value.
A saved summary is not a substitute for a report.

## Read the Examples

- [Prepared statements](fixtures/mysql-evidence-prepared-synthetic.json):
  execute events 10 and 16 link to prepare 0, even after reset. After
  close at 18, reuse of the same handle links execute 21 to prepare 19.
  A handle is local to one connection. Its raw ID is not in the output.
- [Multiple results](fixtures/mysql-evidence-multiple-synthetic.json):
  execute 3 on connection 0 has two complete binary result sets (two rows
  and zero rows) and a final standalone OK. That is **one command**, three
  reply parts, not three data sets. Connection 1 uses classic EOF.
- [Recovery](fixtures/mysql-evidence-recovery-synthetic.json): on connection
  0 the second part of execute 6 ends in ERR at 14. The first set stays
  complete. The next execute also fails at 16. A new prepare completes at
  19, but the next status sample is at 21 and still has `IN_TRANS` set.
  Conversely, connection 1 sees status at 3 **before** a later command
  completes successfully at 6. Neither sequence proves a retry, COMMIT,
  ROLLBACK or continuity of the same database transaction.
- [Open exchanges](fixtures/mysql-evidence-pending-synthetic.json) and
  [capture gaps](fixtures/mysql-evidence-gaps-synthetic.json) exit 3.
  A missing preparation does not erase an actual error reply. A withheld
  socket has no usable event prefix. Loss can also occur without a socket.

## Compare Client Completions

Use an ordered `mysql_classic_exchange_trace`. Count one **terminal
command reply** per completed or failed command. A prepare with outstanding
metadata or a result with `MORE_RESULTS` is not final. An ERR that ends
a chain counts once, even if earlier parts succeeded. Backend-only
events cannot establish these boundaries for a [comparison](cli-recipes.md#compare-client-completions) (exit 2).

```sh
gewyvern evidence mysql --report docs/fixtures/mysql-evidence-prepared-synthetic.json --client-completed 6
gewyvern evidence mysql --report docs/fixtures/mysql-evidence-pending-synthetic.json --client-completed 3 --json
```

The prepared trace has ten commands but **six** terminal replies (exit 0).
Two long-data sends and two closes expect no reply and are not pending.
The pending trace has three terminal replies, three open commands and
one close. One ERR is observable without a matching preparation. That
missing link and the open commands remain gaps despite equal counts
(exit 3). Inspect `awaiting` on each pending command for the next boundary.

## Produce an Ordered Trace

A client adapter must supply a contiguous, ordered **command-phase**
sequence for each physical connection, beginning at a command boundary.
Use a new entry on reconnect or session replacement. Never merge pool
members or sort events from different connections together. If you cannot
preserve continuity, stop the trace rather than joining two partial runs.
There is no packet decoder or loss detection for this input. An adapter
must never record SQL, names, values, parameters, error text, session
identifiers or authentication material. Use consistent connection-local
numeric aliases for statement handles.

This example has a successful prepare, an error on execute, then a
successful reset. Event 5 supplies the next status, **not** the state at
the error.

```json
{
  "schema_version": 1,
  "kind": "mysql_classic_exchange_trace",
  "connections": [
    {
      "deprecate_eof": true,
      "events": [
        {"type": "stmt_prepare"},
        {"type": "prepare_ok", "statement_id": 7, "parameters": 0, "columns": 0},
        {"type": "stmt_execute", "statement_id": 7},
        {"type": "error", "errno": 1064, "sqlstate_bucket": "42000"},
        {"type": "stmt_reset", "statement_id": 7},
        {"type": "ok", "status_flags": 3},
        {"type": "stmt_close", "statement_id": 7}
      ]
    }
  ]
}
```

All tags are named JSON objects. Use only the fields listed here.
`deprecate_eof` is the negotiated boolean, not a server version guess.

| `type` | Fields and interpretation |
| --- | --- |
| `query` | COM_QUERY. May have several reply parts. Rows must be `text_row`. |
| `stmt_prepare` | COM_STMT_PREPARE. Expect `prepare_ok` and the declared metadata, or `error`. |
| `prepare_ok` | `statement_id` (u32), `parameters` and `columns` (u16 counts). Emit exactly that many `parameter_def` and then `column_def` tags, in separate blocks. The handle becomes usable only after all metadata. |
| `stmt_execute` | `statement_id`. Same reply grouping as a query; rows must be `binary_row`. |
| `stmt_send_long_data` | `statement_id` and zero-based `parameter` (u16). No data in the trace and no reply expected. |
| `stmt_reset` | `statement_id`. One OK without more results or an error. Does not close the statement. |
| `stmt_close` | `statement_id`. Ends the association. No reply expected; not a server acknowledgment. |
| `result_start` | `columns` (1..65535), then that many `column_def` tags. |
| `parameter_def`, `column_def`, `metadata_end` | No fields. After **each nonempty metadata block**, include `metadata_end` for the classic metadata EOF only when `deprecate_eof` is false. Not a result or status sample. |
| `text_row`, `binary_row` | One tag per row, no contents. A result can have zero rows. |
| `ok`, `eof` | Required `status_flags` (u16). Use `ok` for standalone success. A result ends with `eof` in classic mode, `ok` with deprecated EOF, or `error` in either mode. |
| `error` | `errno` (1..65535) and `sqlstate_bucket` (`28000`, `42000` or `other`). Ends the command, including an unfinished row stream. No status field. |

Use full metadata, sequential commands and non-cursor results only.
Exclude optional metadata omission, cursor fetches, OUT-parameter sets,
LOCAL INFILE, connection reset and authentication exchanges. Do not use
these tags as a general MySQL wire validator. See MySQL's
[prepare response](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_stmt_prepare.html),
[execute](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_stmt_execute.html),
[reset](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_stmt_reset.html),
[close](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_stmt_close.html) and
[long data](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_stmt_send_long_data.html)
descriptions.

## Machine Contract

`--json` emits `mysql_evidence` v1. All indexes are **zero-based**.
`observations[i]` corresponds to input `connections[i]`. Check `source_kind`
before comparing reports. Neither source proves application-level success.
Text shows at most eight command examples, prioritizing pending replies
before errors. For long chains it shows the first four parts and the last.
Use JSON for all commands and parts.

- Only a backend report carries `incomplete`, `counters`, `remote_tcp_port`,
  `scope_sha256` (not a run ID), per-socket `events` and the authentication,
  NULL and empty-value counts. It never repeats paths, cookies or local
  ports. Only a trace has `exchange_summary` and `observations[i].exchange`.
- For a trace, look up a command by `request_index` in `exchange.commands`.
  Its `prepare_index` refers to the matching prepare request. Each entry in
  `parts` is a standalone OK, an error or a result stream. A part's
  `status.more_results` keeps the same command open. `multi_part_commands`
  counts at least two observed parts; `multi_result_set_commands` requires
  at least two **complete row sets**, including empty sets. An open command
  has `awaiting` and no `end_index`. `no_response_expected` is not success.
- `errors[]` gives the source `event_index` and, for a trace only, the
  `request_index` and zero-based `part_index`. `next_success_index` means
  the first subsequent complete successful reply on that connection.
  `previous_status` and `next_status` are the nearest observed samples,
  not inferred states. Null means no such evidence. `last_observed_status`
  may predate the error. A terminal error alone is not a coverage gap.
- Only a standalone OK or a successful result terminator contributes a
  status sample. The reader tests the
  [status bits](https://dev.mysql.com/doc/dev/mysql-server/latest/mysql__com_8h.html)
  independently: `IN_TRANS` (1), `AUTOCOMMIT` (2), `MORE_RESULTS` (8).
  Entry/exit counts compare consecutive samples on the same connection,
  not inferred transaction starts or commits. See the
  [result boundaries](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_com_query_response_text_resultset.html),
  [binary results](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_binary_resultset.html),
  [multi-result replies](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_command_phase_sp.html)
  and [ERR fields](https://dev.mysql.com/doc/dev/mysql-server/latest/page_protocol_basic_err_packet.html).

| Exit | Meaning |
| --- | --- |
| 0 | `observed` with no detected gap. An error can be fully observed. |
| 3 | `gaps` or `no_observations`. On stdout check `completion_check` if requested, then counters, `gap_connection_indexes`, `unmatched_statement_indexes` and open commands. |
| 2 | Invalid options, file or evidence. No partial report. With `--json`, a single error on stderr: `evidence_mysql_options_invalid`, `evidence_mysql_read_failed` or `evidence_mysql_report_invalid`. |

Both sources admit up to 64 connections. Backend rows allow 32 events;
traces allow 256. Oversized arrays, contradictory order, duplicate active
handles, inconsistent loss flags and unrecognized event fields fail the
whole input. Unknown backend **top-level** annotations are ignored, not
copied into the report. Trace envelopes reject extra fields.

## Reproduce Offline

```sh
cargo test --locked -p gewyvern --test mysql_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd mysql_evidence
cargo test --locked -p gewyvern --lib live_capture::mysql::memory::
```

Tests exercise every prefix of the complete trace examples, bounded windows
and the [prior Linux summary](fixtures/gewyvern_mysql_cli_linux_x86_64_20261127.json)
inside synthetic envelopes. The CLI suite also runs
[512 synthetic connections](../tests/machine_error_contract_tdd/mysql_matrix.rs)
across eight reply shapes, both EOF modes, query/execute and all pairs
of transaction/autocommit bits. The memory check runs the production parser's
step function with a host C compiler on macOS or Linux. On Linux add
`cargo test --locked -p gewyvern --lib live_capture::linux::mysql::`
to verify map rendering. No BPF attach, live MySQL service or new field
coverage is implied. See the [in-memory baseline](performance-baselines.md#saved-mysql-reader)
for the two maximum-window cases.

## Maintaining the command rules

[command.gewy](../src/evidence/mysql/command.gewy) defines the offline decisions.
An unanswered multi-part command remains open. Count completed result sets
separately from observed parts, and count transaction transitions only after
a baseline status sample. The Rust reader validates metadata order, statement
identity and the exact position of the next result.

Use `cargo dev check evidence mysql` to preflight the rules and
`cargo dev test evidence mysql` for the [Rust bindings](../src/evidence/mysql/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test mysql_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.

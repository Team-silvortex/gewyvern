# Which SMTP recipients were included in an accepted transaction?

Available since Gewyvern 2.9.3.

Start with a local file. No SMTP connection, credentials, configuration,
capture privileges or state directory are needed. These examples are synthetic.

```sh
gewyvern evidence smtp --report docs/fixtures/smtp-evidence-partial-synthetic.json
gewyvern evidence smtp --report docs/fixtures/smtp-evidence-recovery-synthetic.json --json
gewyvern evidence smtp --report docs/fixtures/smtp-evidence-backend-synthetic.json --json
```

In the first example the server replies **450, 251, 550** to three RCPT
commands. Only the second slot is eligible. DATA gets **354** (permission
to send the body); only the **250 after the terminator** establishes
acceptance by this server. That makes one submitted slot, not three.
It does **not** prove mailbox delivery, durable storage or an end user read.

## Choose the evidence

| Input v1 | What the reader can establish | What is absent |
| --- | --- | --- |
| [Saved capture-smtp report](live-smtp.md), `smtp_data_turns` | Readiness, refusal before the body, post-dot result and gaps per socket. | MAIL and RCPT decisions, pipelined command links, recipient counts and recovery. No `exchange_summary`. |
| Independent `smtp_exchange_trace` | Per-command replies and per-recipient decisions, DATA stages, resets and later submissions on that same connection. | Raw SMTP parsing, addresses, content, identity across connections and proof of a retry. |

Do not rename a capture, a packet candidate, an analysis summary or a Linux
campaign file to make a trace. The current observer does **not** generate
the second format. Use independently observed, ordered metadata only.
If the order is uncertain, do not reconstruct it from timestamps or codes.

## Compare Client Completions

In this checkout, both input formats support either count or both.
Use attempts in the same window, not the number of recipients:

```sh
gewyvern evidence smtp --report docs/fixtures/smtp-evidence-recovery-synthetic.json --client-completed 3 --client-accepted-messages 1
gewyvern evidence smtp --report docs/fixtures/smtp-evidence-backend-gaps-synthetic.json --client-completed 1 --client-accepted-messages 1 --json
```

- `--client-completed` counts terminal **DATA attempts**: a DATA
  refusal before the body, or a linked post-dot acceptance or refusal.
  The recovery example has one of each (554, 451, 250). MAIL, RCPT,
  RSET and 354 alone do not complete an attempt.
- `--client-accepted-messages` counts just `totals.accepted`. Only the
  third attempt was accepted by this server. A 250 without a valid
  submission does not count. An ordered trace can rule out acceptance
  when all recipients were refused; a DATA-only report cannot tell you
  which recipients were eligible.

In the second example both [counts](cli-recipes.md#compare-client-completions)
agree, but the capture is incomplete (exit 3). A missing final reply
leaves acceptance unknown, not rejected. The agreement does not
establish mailbox delivery or clear the original gaps.

## Read a transaction

This is a complete, independently normalized trace. All indexes are
zero-based. The optional `reply_to` records an independently known command
event index on the same connection. It is **not** an SMTP wire field.

```json
{
  "schema_version": 1,
  "kind": "smtp_exchange_trace",
  "connections": [{
    "pipelining": true,
    "events": [
      {"type":"mail"},
      {"type":"rcpt","recipient_index":4},
      {"type":"rcpt","recipient_index":1},
      {"type":"rcpt","recipient_index":7},
      {"type":"data"},
      {"type":"reply","smtp_code":250},
      {"type":"reply","smtp_code":450},
      {"type":"reply","smtp_code":251},
      {"type":"reply","smtp_code":550},
      {"type":"reply","smtp_code":354},
      {"type":"end_of_data"},
      {"type":"reply","smtp_code":250,"reply_to":10}
    ]
  }]
}
```

Read `exchange_summary.transactions[0]`. Its `recipients[1]` is alias 1,
command 2, reply 7, code 251, `submitted: true`. The other two stay false.
Follow `observations[0].events[7].command_event_index` back to 2. Event 11
links to the dot (10), not the DATA command (4). `transaction_index` is
report-wide; `recipient_position` is local to that transaction. Both halves
of a matched turn carry the same links. An alias is a local unsigned 32-bit
number, not an address. Repeated aliases are separate RCPT attempts.

- Start after greeting and negotiation. Record one complete `reply` per
  command, **not** one per line of a multiline reply. Use integer codes
  200 through 599. Unexpected codes for the phase do not establish success.
- Record `mail`, `rcpt`, `data`, `end_of_data`, `noop`, `rset`, `quit`
  and optional transport `disconnect` only as observed. A dot-stuffed line
  is not `end_of_data`. Omit the entire body. Do not include addresses,
  authentication data, headers, raw reply text or server identifiers.
  The trace is strict: no extra fields, nulls or positional records.
- Omit `pipelining` (default false) for serial exchanges. Set it true only
  for negotiated PIPELINING. Pair in FIFO order, never by reply text.
  DATA, NOOP and QUIT must end their group. The dot can start a group
  with the next MAIL or RSET. An incomplete group's unconfirmed replies
  remain ambiguous. A closing 421 stops the connection but does not confirm
  a tentative 250 earlier in a short group. A supplied `reply_to` can identify a later pending
  command while leaving skipped commands missing. A conflicting reference
  invalidates tentative FIFO links, not a previously confirmed transaction.
  Stale references never consume another reply. After an order violation, an explicitly
  linked successful RSET or MAIL is required to reestablish ordering.
  No command can reopen a transaction inside the body.
- This subset excludes AUTH, TLS negotiation, BDAT, LMTP per-recipient
  finals and enhanced status text. See [RFC 5321, command replies](https://www.rfc-editor.org/rfc/rfc5321#section-4.3.2)
  and [RFC 2920, command groups](https://www.rfc-editor.org/rfc/rfc2920#section-3.1).

## Interpret the result

The output is `smtp_evidence` v1. Check `assessment` and `source_kind`
before using the counters. A gap on one connection does not erase other
completed turns. The text view is a bounded preview; use `--json` for all links.

| Evidence | Report |
| --- | --- |
| MAIL 250, then RCPT 250 or 251 | `rcpt_accepted` counts eligible slots, **not** submissions. 4xx and 5xx are separate. After a refused MAIL, pipelined negative RCPT replies are `blocked`, not evidence of bad mailboxes. |
| Both accepted and rejected RCPTs | `partially_accepted` counts mixed envelopes even if DATA later fails. `all_rejected` requires every RCPT to be explicitly refused. |
| DATA receives 4xx / 5xx | `totals.data_temporary_failures` / `data_permanent_failures`. No body handoff inferred. |
| DATA 354, then no dot or no final reply | `awaiting_body_end` or `awaiting_final_reply`; acceptance is unknown. |
| Dot followed by 4xx / 5xx | After a witnessed 354, a linked refusal counts in `final_temporary_failures` / `final_permanent_failures` even if a RCPT reply is missing. The gap remains; no recipients are submitted. |
| Dot followed by 250 | `totals.accepted` counts confirmed transactions. In traces only eligible slots become `submitted_recipients`. All RCPTs refused followed by 354 and a drain dot cannot create a submission; even a 250 here leaves a gap. |
| RSET 250 | Discards the open envelope. An explicit negative RSET or a successful NOOP does not. A missing or unexpected RSET reply increments `reset_unknown` and breaks the envelope link. A 421, QUIT 221 or disconnect ends the connection. |

In the [recovery example](fixtures/smtp-evidence-recovery-synthetic.json),
DATA is refused with 554. RSET succeeds. The next dot (16) receives 451
at event 20, after the third MAIL has already been sent at 17. Its MAIL
reply is 21 and its final 250 is 25. The third transaction points to the
second through `recovered_after_transaction_index: 1`. This counts a
subsequent success after an explicit failure or reset, not the same
message, not a client retry policy, and never recovery across sockets.

## Exit codes and limits

- **0**: observations, including explicit rejections. Do not treat this as
  a successful mail submission.
- **3**: a count mismatch, [trace gaps](fixtures/smtp-evidence-gaps-synthetic.json),
  [capture gaps](fixtures/smtp-evidence-backend-gaps-synthetic.json) or no
  observations. Read `gap_connection_indexes`, event `issues`, and capture
  counters. A controls-only trace does not establish a mail transaction.
- **2**: input error. With `--json`, stderr carries `evidence_smtp_options_invalid`,
  `evidence_smtp_read_failed` or `evidence_smtp_report_invalid`; stdout is empty.

One regular, non-symlink UTF-8 JSON file, at most 2 MiB. Traces allow up
to 64 independent connections with 256 ordered events each. Captures
retain the two 64-slot direction maps, canonical unique socket cookies and
20 server replies per socket, including unexported turns. Saved labels,
phase order and `incomplete` must agree with the events, socket outcomes
and loss counters. The output carries a scope digest, not the cgroup
path, socket cookie or client port. Saved narrative is not evidence.

## Maintaining the submission rules

Edit [`submission.gewy`](../src/evidence/smtp/submission.gewy) to change the
offline policy. For example, follow the `rcpt` rows for 250..251, the
`data` row for 354 and the `end_of_data` rows for 250. The no-eligible-slot
and uncertain-order guards precede acceptance. Changing a final transition
affects both trace interpretation and validation of saved result labels;
it never fills in missing envelope evidence.

The [declarations](gewylang-contract.md#generated-rust-bindings)
generate `Outcome`, recipient results, issues and both counter banks.
`wire.host` reuses the ordered cursor's typed decisions.

The [compiled selector](gewylang-contract.md#compiled-guard-dispatch)
binds `cause.X` to the `flow` effect only on `finish`. There is no rule table to
load at startup or from the report. These rules do not affect live capture.

- `wire` describes group boundaries, explicit re-anchoring, body scope and
  close. Only the [ordered queue](../src/evidence/framed/ordered.rs) pairs
  command and reply indexes. An unresolved prefix never becomes a trusted pair.
- `state.X`, `unless.X` and `cause.X` test previous state or the reason for
  finishing. `cause.begin` retires the previous envelope when a new MAIL
  starts; end of input does not imply another MAIL.
  `orphan`, `missing`, `gap` and the [host facts](../src/evidence/smtp/policy.rs)
  refer to the trace, not guesses about unseen replies. Reply codes fit u16.
- `flow` chooses lifecycle or summary actions; `next`, `recipient` and
  `issue` select report values. `finish` and `summary` are internal events,
  never trace tags. No match leaves state unchanged.
- The [shared bindings](gewylang-contract.md#saved-evidence-host) resolve
  `count` to a totals field and `tally` to an exchange-only field. The
  `summary` row for a state also supplies the expected saved `result`.
  An observed DATA 354 counts as readiness even if envelope context is
  ambiguous. Only a guarded, accepted final state counts as a submission.
  Missing body ends are counted at `finish`, not on entry to the body.
  [Settlement](gewylang-contract.md#transaction-lifecycle) covers just the
  new envelopes on this connection; recovery never crosses a connection boundary.

Run `cargo dev test evidence smtp` for rule
substitution tests and `cargo test -p gewyvern --test smtp_evidence_tdd`
for the public behavior. The commands at the top exercise the packaged CLI.

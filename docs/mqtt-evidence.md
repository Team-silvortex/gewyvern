# Diagnose Saved MQTT 3.1.1 Evidence

Available since Gewyvern 2.9.1.

Use this reader to tell a broker's **Session Present** or **DUP** flag
apart from a transaction you can actually follow. It reads one local
UTF-8 JSON file (up to 2 MiB), without startup, capture privileges, a
broker connection or a runtime state directory. There is no topic,
payload, client ID or credential input.

## Try It

Run from the checkout root using a build that includes this reader:

```sh
gewyvern evidence mqtt --report docs/fixtures/mqtt-evidence-backend-synthetic.json
gewyvern evidence mqtt --report docs/fixtures/mqtt-evidence-resume-synthetic.json --json
gewyvern evidence mqtt --report docs/fixtures/mqtt-evidence-duplex-synthetic.json
```

| Input kind, version 1 | What the reader can establish |
| --- | --- |
| [`mqtt311_broker_frames`](fixtures/mqtt-evidence-backend-synthetic.json) | Per-socket, broker-to-client metadata from [`capture-mqtt`](live-mqtt.md). The first two sockets both show packet ID 9. There is no evidence they belong to the same session. |
| [`mqtt311_exchange_trace`](fixtures/mqtt-evidence-resume-synthetic.json) | A separate ordered trace supplied by the caller. Two resumptions link one QoS 2 publication, a repeated PUBLISH and a repeated PUBREL to one PUBCOMP. The live collector does **not** produce this trace. |

In the second example, `exchange_summary.transactions[1]` starts at
`connections[0].events[3]`. PUBREC and PUBREL are at connection 1, events
2 and 3. The first observed PUBCOMP is connection 2, event 2.
`totals.publishes_by_qos[2]` is **2** (frames), while
`exchange_summary.completed_qos2` is **1** (handshakes). This is not a count
of distinct application messages.

## Compare Client Completions

Use `mqtt311_exchange_trace`. Count **completed QoS 1 and QoS 2 handshakes
in both directions**, including those closed on a later connection. Count
one at the matched PUBACK or final PUBCOMP, not at PUBLISH, PUBREC or
PUBREL. Exclude QoS 0, retries and repeated controls. Omit the option if
the client reports only sends, one direction or application deliveries.

```sh
gewyvern evidence mqtt --report docs/fixtures/mqtt-evidence-resume-synthetic.json --client-completed 2
gewyvern evidence mqtt --report docs/fixtures/mqtt-evidence-reset-synthetic.json --client-completed 1 --json
```

The first agrees on two handshakes after two resumptions (exit 0).
The second agrees on one but still exits 3. A session reset ended a
different pending transaction; it did not complete it. Neither a reset
nor a missing acknowledgement proves capture loss.

Broker-only frames reject the [comparison](cli-recipes.md#compare-client-completions)
(exit 2). Without the option, `incomplete` and TCP counters report capture
coverage separately. A counter-only gap has no attributable connection.

## Supply A Trace

Only use a trace when an independent source knows both sides of one
ordered exchange. Give each broker/client identity pair a **file-local,
nonzero unsigned 32-bit** `session_tag`. Reuse it across that pair's
successive connections, not across different brokers or clients. Never
supply a real client ID. Each row describes the CONNECT clean-session
flag and starts at the broker's CONNACK. Use these exact field names:

```json
{
  "schema_version": 1,
  "kind": "mqtt311_exchange_trace",
  "connections": [{
    "session_tag": 1,
    "clean_session": false,
    "events": [
      {"from":"broker","frame":{"type":"connack","return_code":0,"session_present":false}},
      {"from":"client","frame":{"type":"publish","qos":1,"dup":false,"retain":false,"packet_id":7,"payload_bytes":16}},
      {"from":"broker","frame":{"type":"puback","packet_id":7}}
    ]
  }]
}
```

- Rows for one tag must be in chronological order, not overlapping. Keep
  event order, direction (`client` or `broker`), identifiers and collisions
  intact. Do not sort socket cookies, infer client responses, or join
  different files to construct this sequence. The reader cannot verify
  the supplied identities, ordering or omissions.
- The limit is 64 connections and 256 events per trace connection,
  including CONNACK. A saved capture instead has at most 32 broker
  frames per socket and carries no `from` wrapper or session tag.
- A failed CONNACK (return code 1..5) must have Session Present false
  and be the only frame. A successful clean session must not report
  Session Present. Neither a refusal nor a missing answer proves a
  previous session was lost.
- PUBLISH requires `qos`, `dup`, `retain`, `packet_id` and `payload_bytes`.
  QoS 0 requires explicit `null` and DUP false. Other packet IDs are
  1..65535. The payload length plus the shortest possible variable
  header must fit the collector's 1 MiB Remaining Length limit.
- PUBACK, PUBREC, PUBREL and PUBCOMP take only `type` and `packet_id`.
  Broker-only SUBACK adds 1..8 `codes` (0, 1, 2 or 128); UNSUBACK
  has an ID and PINGRESP only a type. They are observations, not
  publish acknowledgements. This is not a general packet log or an
  MQTT 5, subscription-request, timeout or persistence analyzer.

## Read The Associations

The trace uses the [MQTT 3.1.1 packet identifier, session and QoS rules](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/os/mqtt-v3.1.1-os.html)
(sections 2.3.1, 3.2.2.2, 3.3.1 and 4.3-4.4).

| Case | Interpretation |
| --- | --- |
| Session Present on an accepted connection | Continue the last accepted persistent row for this tag. Without that context, mark `unlinked_resume`; never borrow another tag's work. Refused attempts do not replace that row. |
| [Accepted without Session Present](fixtures/mqtt-evidence-reset-synthetic.json) | End outstanding transactions as `session_reset`, never completed. A stale PUBCOMP cannot finish them. |
| [Same number in both directions](fixtures/mqtt-evidence-duplex-synthetic.json) | Match by session, original publisher and packet ID. The two directions may overlap. After completion a reused ID starts a new transaction. |
| QoS 0 / 1 / 2 | No confirmation for 0. For 1 require an opposite-direction PUBACK. For 2 require PUBREC, PUBREL, PUBCOMP in order. PUBREL travels **with** the original publisher. |
| DUP PUBLISH | Count the frame and bytes each time. Link a retry only to a compatible outstanding publication before PUBREL, with equal visible QoS, RETAIN and payload length. Equality cannot prove identical contents. First seen with DUP is a gap, not an invented prior copy. |
| Repeated PUBREC or PUBREL | Count separately without advancing twice or moving the first observed step. Only the terminal acknowledgement closes the transaction. |
| [Conflicts or missing steps](fixtures/mqtt-evidence-unresolved-synthetic.json) | Quarantine a colliding publication key until session reset. Ambiguous, unmatched and wrong-stage controls do not advance a transaction. An unfinished transaction is a gap at its origin only after the last row has been examined. |

## Output And Limits

`--json` emits a separate `mqtt_evidence` v1 report. The text view limits
examples and prioritizes problems. All indexes are zero-based.

- `totals` counts observed frames including retries, flags, acknowledgement
  types, refusal codes and SUBACK filter failures. A DUP flag alone does not
  establish that a previous copy was observed.
- `observations[i].events[j]` retains only the frame metadata, sender and
  event index. Trace-only `transaction_index` refers to the report-wide
  `exchange_summary.transactions` list; unmatched or ambiguous controls
  have no such index. Position fields identify both connection and event.
- Only a trace has `exchange_summary`. There is no cross-file state. A
  completed protocol handshake does **not** prove application delivery,
  storage on disk, broker restart or exactly-once application processing.
- Saved socket cookies, local ports and trace tags are not echoed. Only
  a scope digest, not the raw cgroup, is emitted. Frame packet identifiers
  are protocol metadata. A supplied summary cannot override the input
  events. Invalid records reject the entire report.

| Exit | Result |
| --- | --- |
| 0 | Observations, including explicit connection or subscription refusals. |
| 3 | Usable report on stdout: [capture gaps](fixtures/mqtt-evidence-gaps-synthetic.json), unresolved trace, count mismatch or no observations. Not proof of packet loss. |
| 2 | No report. With `--json`, stderr has `evidence_mqtt_options_invalid`, `evidence_mqtt_read_failed` or `evidence_mqtt_report_invalid`. |

## Maintaining The Delivery Rules

Edit [delivery.gewy](../src/evidence/mqtt/delivery.gewy), then rebuild.
The [compiled selector](gewylang-contract.md#compiled-guard-dispatch)
keeps a command boundary distinct from an event without a number. Rules
cannot come from the report. Packet capture, the live DSL and v1 JSON
schema are unchanged.

The [declarations](gewylang-contract.md#generated-rust-bindings) generate
the state, relation and counter mappings. QoS buckets and payload-byte
totals remain host calculations, not selectable counts.

- Both inputs count frames using the numeric CONNACK rules or the
  `command` rows. A PUBCOMP is still an observation if it cannot be linked.
- Only a trace enters `session` after an accepted CONNACK. The selector is
  Session Present (0/1). Linking requires **both** Session Present and
  `previous`: an earlier accepted persistent connection for the same tag
  that allowed continuity. On `session`, `bind: :release` declines future
  continuity without disabling this connection's acknowledgements. A reset
  clears both directions, never rewriting a retained completion.
- The command's `scope` selects the packet-ID namespace before lookup:
  `session_sender` for PUBLISH/PUBREL and `session_peer` for PUBACK/PUBREC/PUBCOMP.
  Both project into one [generated index](gewylang-contract.md#generated-indexes)
  per session, keyed by publisher and packet ID. A new tracked publication
  requires `flow: :begin` and `bind: :replace`; QoS 0 never opens a slot.
  The [host](../src/evidence/mqtt/exchange.rs) always records the observed
  publisher. For `publish`, the number is QoS. `same` compares visible QoS,
  RETAIN and payload length, not message content. The [control route](../src/evidence/mqtt/policy.rs)
  tries the exact event first. Only a miss reaches `control`; a matched rule
  without a state change still counts as a match.
- On packet events, `bind: :release` frees the ID independently of recording
  completion. The shipped rules release only on a matching PUBACK or PUBCOMP.
  `flow` tells the host which position to record or link. `relation` labels
  the event, `next` changes state and `gap: :mark` records uncertainty.
  Once all connections are read, `summary` selects one tally per transaction
  by final state and original QoS. A pending gap belongs to the origin.

The [rule substitution tests](../src/evidence/mqtt/policy/tests.rs)
change only the embedded policy in memory. They check that changing
the PUBCOMP guard can leave a transaction pending **without** removing
the frame, and changing a summary destination leaves the links intact.

## Verify Offline

```sh
cargo dev test evidence mqtt
cargo test --locked -p gewyvern --test mqtt_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd mqtt_evidence
```

The [archive checks](../tests/mqtt_evidence_tdd/field.rs) project the
recorded broker frames from four earlier Linux campaigns using synthetic
socket and segment metadata. They neither rerun a broker nor turn those
campaign summaries into client traces. The [CLI matrix](../tests/machine_error_contract_tdd/mqtt_evidence.rs)
also checks all six QoS 2 control orders for both publishers at four
reconnection boundaries. See the [in-memory baseline](performance-baselines.md#saved-mqtt-reader)
for the separate full-window measurement.

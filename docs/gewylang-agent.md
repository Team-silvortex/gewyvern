# GewyLang: write and verify one .gewy file

Start with this page and one relevant `protocols/<family>/<entry>/main.gewy`.
Which events, order and key justify the result? Name one case that must
not count. GewyLang composes observations; it cannot add a decoder, send
a request or generate kernel bytecode.

## First program

Use this complete file as `demo.gewy`. Count matched CoAP GET exchanges
and flag replies later than 30 ms. A response alone is not a match.

```gewy compile
fn coap_get_rules(limit: u64) =
  |> fragment :udp_packet_meta_fragment
  |> operation :coap_get
  |> transaction :coalesce, overflow: :drain_known
  |> key :local_port, :coap_message_id, :coap_token
  |> timing timeout_ms: $limit
  |> reason_model :coap_get_path_reason
  |> observe pred: "udp_message_observed:local_to_remote:coap_get", stage: :datagram_observed, event: :udp_datagram_seen, narr: :udp_datagram_sent, dedupe: false, mod: :client, phase: :send_request
  |> observe pred: "udp_message_observed:remote_to_local:coap_get", stage: :datagram_observed, event: :udp_datagram_seen, narr: :udp_datagram_received, dedupe: false, mod: :client, phase: :receive_response

template :coap_get_path
|> window(duration_ms: 5000, lateness_ms: 200)
|> use :coap_get_rules, 30
|> param :udp_packet_meta_fragment.sample_payload_offsets, "0..128"
```

Read bottom up. The one `template` calls a pure `fn` via `use`. One `|>` call
per line. Use `:atoms` for IDs, quoted strings for compound predicates,
`$name` for parameters. Put positional arguments first. `observe` emits a
timeline stage and a reason event; keep distinct phases in one module and
both directions non-deduplicating. Here `coalesce` keeps the first start on
a repeated key. `timing` measures elapsed time; it does not schedule a retry.

## Verify offline

At the repo root, [build the CLIs](../README.md#run-it-locally).
Stop on a failed check.

```sh
./target/lean/gewyc findings demo.gewy --json
./target/lean/gewyc envelope demo.gewy --json
./target/lean/gewyvern --dsl demo.gewy --log-file /dev/null --summary-only --json
```

1. Require an empty `payload.findings`. Exit zero alone can mean a report
   was produced. Use `code`, `line` and `column` when present; fix and rerun.
   Missing output is not success.
2. Keep only `payload.status` (e.g. `jq '.payload.status'`). Require `has_binding: true`,
   `has_diagnostics: true`, `finding_count: 0`. This checks the program, not traffic.
3. Read the runtime JSON at the root, not under `payload`. Confirm
   `ingest_mode: "demo"`. The two synthetic replies take 10 ms and 30 ms.
   Change only the last argument of `use` and repeat:

| Argument | `program_timing.completed` | `program_timing.late` | Why |
| --- | --- | --- | --- |
| `30` | 2 | 0 | Exactly on the deadline counts as on time. |
| `29` | 2 | 1 | A late reply still completes its exchange. |
| `true` | Do not run | Do not run | `payload.findings[0].code` is `GEWYC-PARSE-ARGUMENT-TYPE-MISMATCH`. |

## Adapt to the task

Query `./target/lean/gewyc catalog --json` for IDs in `payload.index`, then
`catalog transactions coap_get --json`. Before writing source, try
`./target/lean/gewyc preflight docs/examples/coap-get.preflight.json --json`.
Fix [draft findings](gewyc-json.md#preflight-surface) until `payload.valid`.

Choose at most one completion policy: `sequence` for ordered phases,
`transaction` for keyed requests and replies, `branch` for alternative paths.
For linked rounds see [follow and assert](dsl-reference.md#following-transactions).
Look up [steps and repair codes](gewylang-llm-guide.md#task-index) only as needed.
Reuse the target's vocabulary, required fields and sampling range. If a
capability is missing, name the gap instead of inventing syntax. Keep an
existing `dsl/<template_id>.gewy` mirror byte-identical to its package.

Return the file or diff, checks actually run, observed values and what
remains unverified. Label this demo synthetic. No match is not proof of
failure. Without tools, say **unverified**.

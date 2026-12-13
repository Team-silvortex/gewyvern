# GewyLang Guide For Humans And Language Models

**For a first prompt, use [the one-page agent guide](gewylang-agent.md).**
It includes a complete program, an offline control run and a deliberate type
error. This longer guide is for lookup. Read only the section that answers
the current question and one relevant package entry.

## Task Index

| Task | Open first | Check before proceeding |
| --- | --- | --- |
| Discover what this build supports | [Query the compiler](#query-the-compiler) | Use the operation's key and retry constraints, not those of a similar protocol. |
| Generate a file from JSON | [Preflight](#preflight-a-draft), then [generate](#generate-a-program) | Pass the reviewed draft itself, not a report or a proposed patch. |
| Write a new file | [Generation contract](#generation-contract) and [syntax](#canonical-syntax) | One template; helper functions before it. |
| Change an observation | [Rule calls](#rule-calls) and [vocabulary](#stable-value-vocabulary) | A stage and a reason event can share a predicate without proving an exchange. |
| Match ordered stages or pair requests | [Completion policies](#completion-policies) | Pick one policy; preserve key fields and both directions. |
| Check linked rounds | [Chain assertions](dsl-reference.md#chain-assertions) | Check a whole path, not a count of intermediate replies. |
| Model alternatives, overlaps or repetition | [Branches](#conditional-paths), [partition](#interleaved-requests), [fields](#cross-stage-fields), [repeat](#bounded-rounds) | Use declared phases; do not introduce loops or mutable variables. |
| Interpret elapsed time | [Window and timing](#window-and-timing) | Distinguish late, pending, timed out and missing evidence. |
| Reuse a function across files | [Composition](#function-and-package-rules) | Check the include graph and argument kinds. |
| Fix a rejection | [Validation loop](#validation-loop) and [repair codes](#repair-by-code) | Use the structured code, then recheck the changed file. |

To edit a shipped entry start from `protocols/<family>/<entry>/main.gewy`.
Read its `template :id`; if `dsl/<id>.gewy` exists, keep the two files
byte-identical. Do not create a new mirror just because an entry lacks one.

All generated source must follow the
[GewyLang Canonical Style Standard](gewylang-style.md).
Compiler stage names and versions are defined by the
[GewyLang language and IR contract](gewylang-contract.md).

## Query the Compiler

No entry file or runtime session is needed. Use the local
[capability catalog](gewyc-json.md#catalog-surface) before guessing IDs:

```sh
./target/lean/gewyc catalog --json
./target/lean/gewyc catalog predicates udp_message_observed --json
./target/lean/gewyc catalog transactions coap_get --json
./target/lean/gewyc catalog constraints observe --json
./target/lean/gewyc catalog parameters udp_packet_meta_fragment.sample_payload_offsets --json
```

Start with `payload.index` if the name is unknown. Otherwise request the
single entry directly. For CoAP GET, read
`payload.sections.transactions.coap_get.key.required` and `key.optional`.
Use the **whole** required tuple; do not substitute `coap_message_id` alone.
An opaque field can participate in equality without being a branch register.
Use the entry's `sample_prefix_bytes` to size the range, then run the
[validation loop](#validation-loop). A listed predicate does not imply
transaction support, live collection or a successful exchange.

## Preflight a Draft

Before writing a new program, adapt the [CoAP JSON draft](examples/coap-get.preflight.json).
Use bare IDs, raw predicate strings and ordered steps, not lines of DSL.

```sh
./target/lean/gewyc preflight docs/examples/coap-get.preflight.json --json
```

Use `-` instead of a path for standard input. Stop on nonzero exit. On
success require `surface_id == "gewyc.preflight"` and `payload.valid == true`.
If false, use each finding's `code`, `path` and `details` to change the draft
and recheck. Never run `suggestion` as a command. For example, removing
`coap_token` from the explicit key reports `transaction_key` at `/steps/1`;
restore the missing field, not a token value. Shortening the prefix to
`0..64` reports `missing_samples` and suggests `0..128`.

For a [reviewable JSON Patch](gewyc-json.md#review-a-repair), add `--patch`
to `preflight --json`. A nonempty `payload.repair.patch` includes the whole
draft in its first `test`. Keep it private. Review and apply the full list
to a copy or discard it. Never skip a failed test. For `partial`, use
`repair.remaining` to find unresolved entries in the original findings.
Even for `complete`, recheck the edited draft before generating source.

## Generate a Program

Check the [draft fields and defaults](gewyc-json.md#preflight-surface).
For instance, omitted events stay `none`; the compiler does not guess
which reason events you intended. Generate from the approved draft:

```sh
./target/lean/gewyc generate docs/examples/coap-get.preflight.json --out target/coap-get.generated.gewy
./target/lean/gewyc findings target/coap-get.generated.gewy --json
./target/lean/gewyc envelope target/coap-get.generated.gewy --json
./target/lean/gewyvern --dsl target/coap-get.generated.gewy --log-file /dev/null --summary-only --json
```

Stop on any failure. Follow the [validation loop](#validation-loop).
In this synthetic demo, expect two completions and zero late replies.
Change `steps[2].options.timeout_ms` from 30 to 29 in a copy of the draft
and regenerate: both still complete, but one is late.

For in-memory use, send the draft to `gewyc generate - --json`.
Read [the report](gewyc-json.md#generate-surface), not stderr, for
`payload.source`. The compiler checks full binding equality, not whether
the program answers the user's question. Keep a positive and a negative
example for the intended behavior.

## Language Identity

GewyLang is a narrow, declarative binding language. It selects and
parameterizes prebuilt gewyvern runtime capabilities. It does not generate
eBPF bytecode and is not a general-purpose programming language.

The compile boundary is:

```text
Syntax v1 -> Expanded AST v1 -> Binding IR v1 -> Analysis IR v1
```

`TemplateBinding` is Binding IR. Analysis IR is the diagnostics-enriched
program/reason projection. Neither stage is eBPF bytecode.

## Generation Contract

When generating new source, obey these rules:

1. Emit exactly one `template :id` entry head.
2. Put one pipeline call on each line.
3. Use parenless calls except for the inline two-field `window(...)`.
4. Put reusable behavior in pure `fn name(...) =` units before the template.
5. Use `let` only inside a function unit; bindings are immutable and local.
6. Use `$name` for parameters and local bindings.
7. Use `include` for source composition and `use` for function application.
8. Use positional arguments before named arguments; never reverse that order.
9. Do not invent pipeline step names, fragment ids, parameter keys, signal ids,
   or built-in narratives.
10. Check [compiler results](#validation-loop) before reporting success.

Canonical style:

```gewy compile
//! Minimal UDP observation package.

/// Reusable capability and rule bundle.
fn udp_rules(model_name: atom, dedupe: bool = true) =
  let transport = "datagram_observed:udp"
  |> fragment :udp_packet_meta_fragment
  |> fragment :route_meta_fragment
  |> fragment :sock_lineage_fragment
  |> operation :datagram_exchange
  |> program_model $model_name
  |> program_rule pred: :process_bound, stage: :process_bound, narr: :process_bound, dedupe: $dedupe
  |> program_rule pred: $transport, stage: :datagram_observed, narr: :udp_datagram_observed, dedupe: $dedupe

/// Single package entry.
template :udp_observer
|> window(duration_ms: 5000, lateness_ms: 200)
|> reason :udp_datagram_l1
|> use :udp_rules, :udp_observer_model
|> param :sock_lineage_fragment.capture_comm, true
```

## Canonical Syntax

```text
fn function_name(required: atom, optional: bool = true) =
  let local_name = :value
  |> step :single_argument
  |> step positional, named: value

template :template_id
|> window(duration_ms: 5000, lateness_ms: 200)
|> use :function_name, :argument, optional: false
```

Accepted source values include:

- atoms: `:identifier` (or a step-specific identifier path such as `:fragment.field`)
- strings: `"text"`
- booleans: `true`, `false`
- unsigned integers: `5000`
- placeholders: `$name`
- named arguments: `name: value`

Quoted strings decode exactly five escapes: `\"`, `\\`, `\n`, `\r`, and `\t`.
All other backslash escapes are invalid; do not emit JSON-style `\u` escapes.
Never emit raw control characters inside strings; use `\t`, `\n`, or `\r`.
Parentheses inside quoted strings are literal text. Outside strings, a
parenthesized call has exactly one outer `(` ... `)` pair and cannot nest calls.
Inline `window` accepts only `duration_ms` and `lateness_ms`, exactly once each.
Never emit duplicate keyword fields; duplicate rule aliases are also invalid.
Argument lists cannot contain leading, trailing, or repeated commas.
Every named argument requires a value after `:`.
`let` bindings use exactly one unquoted `=`; parameter defaults use at most one.
Keep each source file at or below 256 KiB; split larger programs with packages and includes.

Comments:

- `# comment`
- `/* block comment */`
- `//! module documentation`
- `/// next function or template documentation`

## Pipeline Steps

These are the complete current step names. `template` is the entry head,
not a call prefixed by `|>`.

| Step | Purpose |
| --- | --- |
| `template` | Declare the single entry template. |
| `window` | Select a window profile or set `duration_ms` and `lateness_ms`. |
| `reason` | Select a built-in reason profile. |
| `fragment` | Add a prebuilt fragment capability. |
| `program_model` | Name the program-flow model. |
| `reason_model` | Name the declarative reason model. |
| `operation` | Name the program operation. |
| `sequence` | Require an ordered subsequence on a flow or one socket. |
| `branch` | Choose the first completed path by default. |
| `key` | Compose a transaction key from 1..4 approved fields. |
| `reply` | Retire a matching request with or without selecting the result. |
| `follow` | Link resolved rounds using a declared pair, successor request and shared marker. |
| `assert` | After `follow`, check allowed terminals, exact alternative reply paths and per-chain latency budgets. |
| `partition` | Track overlapping paths by socket plus 1..4 fields. |
| `when` | Name the terminal first, then list its ordered observation phases. |
| `bind` | Remember one host-projected unsigned field on a required branch phase. |
| `compare` | Compare a later phase's field with a bound value before advancing. |
| `repeat` | Match bounded whole rounds of an ordered phase block. |
| `optional` | Allow one non-terminal phase to be absent wherever it appears. |
| `timing` | Measure a sequence, branch or supported transaction and compare elapsed time with an observation threshold. |
| `transaction` | Correlate two directional observations with retry and capacity overflow policies. |
| `observe` | Emit one program rule and one reason rule from a single observation. |
| `program_rule` | Add one program-flow rule. |
| `reason_rule` | Add one reason rule. |
| `param` | Bind one declared fragment parameter. |
| `evidence` | Override one evidence tier. |
| `include` | Merge another source file before lowering. |
| `use` | Apply a declared function unit. |

Unknown steps are compile errors. GewyLang has no generic assignment,
condition, loop, class, import, macro, or mutation statement.

## Rule Calls

A single observation can drive both the program timeline and its explanation.
Use `observe` when the predicate, narrative, dedupe flag, module and phase are
the same. Give the program signal as `stage` and the reason signal as `event`.
Use named fields only. Keep separate rules for different narratives, scopes,
ordering or deduplication. As with `reason_rule`, this builds a declarative
reason model; it does not append to a built-in reason profile.

```gewy compile
fn record(match: predicate, text: narrative, name: phase) =
  |> observe pred: $match, stage: :datagram_observed, event: :udp_datagram_seen, narr: $text, dedupe: false, mod: :client, phase: $name

template :coap_get_path
|> window :default_5s
|> fragment :udp_packet_meta_fragment
|> operation :coap_get
|> transaction :coalesce, overflow: :drain_known
|> key :local_port, :coap_message_id, :coap_token
|> timing timeout_ms: 1000
|> reason_model :coap_get_path_reason
|> use :record, "udp_message_observed:local_to_remote:coap_get", :udp_datagram_sent, :send_request
|> use :record, "udp_message_observed:remote_to_local:coap_get", :udp_datagram_received, :receive_response
|> param :udp_packet_meta_fragment.sample_payload_offsets, "0..128"
```

One `observe` describes one direction, not a complete exchange. For
[typed UDP exchanges](dsl-reference.md#udp-message-observations), choose
distinct phases within one module. Keep conventional phase names when
you want the existing phase labels in reports. The protocol still checks
the packet structure and provides typed fields to the key matcher.

Named fields for independent rules:

```text
|> program_rule pred: PREDICATE, stage: SIGNAL, narr: NARRATIVE, dedupe: BOOL, mod: :module, phase: :phase
|> reason_rule pred: PREDICATE, event: SIGNAL, narr: NARRATIVE, dedupe: BOOL, mod: :module, phase: :phase
```

Aliases are canonical and mean:

- `pred` -> `predicate`
- `narr` -> `narrative`
- `mod` -> `module`
- `event` -> `key_event` for `reason_rule` and `observe`

Only the two separate rule steps accept positional shorthand for their first
four fields. Always generate named fields. `mod` and `phase` are optional.

## Completion Policies

Put at most one completion policy after `operation`, including expanded functions.
It gates the exported protocol result. It does not discard individual stages,
change rules' `dedupe` settings, schedule retries or send traffic.

- `|> sequence :flow, :begin, :progress, :end` matches a subsequence of the
  retained stages in one flow. Other stages may occur between these.
- `|> sequence :socket, :receive_banner, :send_auth_request, :receive_auth_ok`
  requires packet stages on one socket with nondecreasing timestamps. A new
  first stage restarts only that socket. See [IMAP](../protocols/imap/auth/main.gewy).
- `|> transaction :coalesce` preserves the first pending request on a repeated
  key, as in the compiled CoAP example above. It does not identify which
  attempt produced the reply or calculate per-attempt latency.
- `|> transaction :ambiguous` disqualifies an overlapping key for the rest of
  this window, without blocking other keys. See [TFTP](../protocols/tftp/read/main.gewy).

Either retry policy accepts an optional `overflow:` keyword. Omit it or use
`:stop` to stop matching this flow on the first untracked key beyond capacity.
Use `:drain_known` to keep processing retries and replies for already tracked
keys only. Neither mode raises the 64-key limit or evicts a key. A timed
overflow always marks statistics truncated and suppresses percentiles.

For a sequence, declare 2 to 64 distinct phases, each with one emitting rule
in a single named module. Use `phase` parameters for phase names and `atom`
for scope, retry, overflow and key field names. For a transaction, use two
non-deduplicating typed observations. Add a single `key` step after
`transaction` using the [field table](dsl-reference.md#transaction-keys).
Do not drop required fields, use byte offsets, or repeat phase names.
Omitting `key` keeps the host minimum. Use `partition` instead for branches;
opaque transaction fields cannot be projected into branch variables.

For RADIUS and Kerberos, use the [reply table](dsl-reference.md#transaction-replies).
For example, `|> reply :access_request, :access_challenge, :consume`
prevents a stale reply from completing the request in the access view.
Use `:complete` only for the entry's selected result. Supply the complete
table or omit all reply rules. Do not add them to direct one-to-one exchanges.

For per-result latency, use `|> timing timeout_ms: 1000` and optionally
shorten one rule's threshold, e.g.
`|> reply :access_request, :access_challenge, :consume, timeout_ms: 250`.
Read [reply statistics](export-format.md#reply-statistics) by **both**
`request` and `reply`. Count only `:complete` in the selected result.
Assign unanswered waits to the request, never to a predicted outcome.

For a [linked RADIUS exchange](dsl-reference.md#following-transactions), put
`|> follow :access_request, :access_challenge, :access_request, :radius_state`
after the full reply table. Keep the normal per-round key. Read
`program_timing.replies.follow` separately: two links in a three-round
chain are **not** two extra completed requests. Never invent a link from
ordering, timing or a reused Identifier.

For [chain statistics](export-format.md#chain-statistics), read
`program_timing.replies.follow.chains`. Use `wait` for individual gaps,
`terminals[reply].wait_total` for cumulative wait per completed chain and
`terminals[reply].total` for its end-to-end time. Do not count intermediate
`follow.outcomes` as final results, impute missing starts, or sum percentiles.

To constrain the whole chain, append `, timeout_ms: 3000, max_rounds: 4`
to `follow`, **not** to `timing` or `reply`. Read
[`chains.policy.attributions`](export-format.md#chain-policy) by one-based
round and phase. A missing next request and an unanswered request are
different observations. Do not infer a root cause or add `over_limit` to
timeouts. See the [offline example](examples/radius-chain-limits.gewy).

For explicit expectations, add [assertions](examples/radius-chain-assertions.gewy)
after `follow`. Use one `assert :terminal` allowlist, one `assert :path` per
alternative (reply names, not requests), and/or one `assert :latency` with
`total_ms`, `wait_ms` or `gap_ms`. Read `chains.assertions.verdict` rather than
inferring success from zero failures. Missing or `unknown` is not `pass`.

### Conditional Paths

Use existing predicates to emit phases, then describe the alternatives.
For example, in [SIP denied](../protocols/sip/denied/main.gewy):

```text
|> branch :flow
|> timing timeout_ms: 1000
|> optional :resolve_peer
|> when :client_error, :resolve_peer, :receive_4xx
|> when :server_error, :resolve_peer, :receive_5xx
|> when :global_failure, :resolve_peer, :receive_6xx
```

A 503 without route context selects `server_error`. A route by itself
selects nothing. If another response follows, both stages remain visible,
but only the first completed path sets `program_flows[].outcome`.
For [WebSocket close](../protocols/websocket/close/main.gewy), `branch :socket`
records the first observed direction, not who initiated the close.

Use `atom` parameters for scope and terminal labels and `phase` parameters
for observations. Each phase must have one emitting program rule, all in
one named module. Share prefixes, not suffixes. Never mark a leaf optional
or use a leaf as a prefix.

With `timing`, read `program_timing.branches.terminals.server_error` for
the 5xx count and its own distribution. A 503 alone counts as `observed`
and `untimed`, not a zero-duration response. A route followed by a 503
measures the observed gap, **not** SIP request latency. If only the route
is present, check `branches.waits.resolve_peer`: it has three candidate
terminals and increments the window's wait count only once. See
[branch statistics](export-format.md#branch-statistics).

### Interleaved Requests

Compare the same four **synthetic** observations (A, B, reply B, reply A):

```sh
gewyvern --dsl docs/examples/coap-message-id.gewy --json
gewyvern --dsl docs/examples/coap-partition.gewy --json
```

The [single path](examples/coap-message-id.gewy) waits for A and records
`outcome.stages = [0,3]`. The [partitioned example](examples/coap-partition.gewy)
uses `|> partition :coap_message_id` after `branch :socket` to record
`partitions.outcomes` in completion order: B at 10 ms, A at 30 ms.
Keep key fields stable across a transaction. Use a comparison, not a
partition field, for a value expected to change, such as packet length.
See [limits and overlap handling](dsl-reference.md#partitioned-branches).

### Cross-stage Fields

To require equal Message IDs in the [CoAP example](examples/coap-message-id.gewy):

```text
|> branch :socket
|> bind :send_request, :coap_message_id, :mid
|> compare :receive_response, :coap_message_id, :eq, :mid
|> when :same_id, :send_request, :receive_response
|> timing timeout_ms: 1000
```

Use `:mid`, not `$mid`: the former names a branch register, the latter
would substitute a lexical binding. In typed helpers use `phase` for the
first argument and `atom` for the others. Set `dedupe: false` on both
observations. A nonmatching reply does not consume the wait. Matching IDs
alone are not a complete CoAP exchange key. See
[field guards](dsl-reference.md#field-guards) for types and scope.

### Bounded Rounds

Write each phase once in `when`. Define how often a contiguous block may
occur with `repeat`, not by duplicating phase names:

```text
|> branch :socket
|> repeat :send_text_frame, :receive_text_frame, min: 2, max: 3
|> when :inbound_binary, :send_text_frame, :receive_text_frame, :receive_binary_frame
|> when :outbound_binary, :send_text_frame, :receive_text_frame, :send_binary_frame
|> timing timeout_ms: 1000
```

The [complete program](examples/websocket-rounds.gewy) uses `u64` function
parameters for bounds. Use `phase` for body parameters, and `dedupe: false`
for repeated observations. A repeat also permits a single `when` path.
For zero or more observations use e.g. `repeat :progress, min: 0, max: 4`,
never an unbounded loop or an additional `optional :progress`.
[Check the state budget](dsl-reference.md#bounded-repeats) before generating
long paths. Order alone does not establish transaction identity.

## Window And Timing

Use the [CoAP example](#rule-calls) above for direct request/reply timing.
For multi-step sessions use a sequence instead:

```text
|> window(duration_ms: 5000, lateness_ms: 200)
|> sequence :socket, :hello, :request, :answer
|> timing timeout_ms: 1000
```

The three names must resolve to emitting rules in the same module. The
threshold applies to the whole path, not each transition. It is a positive
`u64` argument no larger than window duration. Omit `timing` for ordinary
qualification without a distribution. It is not a sleep, timer or retry.

Read [program_timing](export-format.md#program_timing) separately from
`protocol_ir`. A route can be timed without proving a successful exchange.
An incomplete path is pending until the frozen event-time horizon is strictly
past its deadline. The lateness allowance never advances the horizon. A
retained late reply replaces the missing-result classification on re-export.
Do not infer a server failure from a missing observation.

## Function And Package Rules

- Function units are composition helpers, not independently executed modules.
- Defaults must be trailing parameters.
- A call may use positional arguments, named arguments, or positional followed
  by named arguments.
- Duplicate, unknown, missing, or extra arguments are compile errors.
- Recursive `use` and cyclic `include` graphs are compile errors.
- An included helper file should not declare its own `template` head.
- A package normally contains `gewy.pkg`, `main.gewy`, and optional helpers.

Minimal manifest:

```ini
name=udp_observer
version=0.1.0
entry=main.gewy
```

## Stable Value Vocabulary

Do not infer vocabulary from names alone. Use the exact tables in
[DSL Reference](dsl-reference.md), especially for:

- [predicates and payload qualifiers](dsl-reference.md#predicates)
- [signal/stage and reason-event ids](dsl-reference.md#stages)
- [narrative templates](dsl-reference.md#narrative-values)
- [fragment parameters](dsl-reference.md#fragment-parameter-schema)
- [evidence tiers](dsl-reference.md#evidence)

For [tunnel fixtures](protocol-capability-map.md#tunnel-header-evidence),
use [tunnel_packet_observed](dsl-reference.md#tunnel-packet-observations)
with an explicit direction. Follow [GRE](../protocols/gre/keepalive/main.gewy),
[VXLAN](../protocols/vxlan/vni/main.gewy) or
[Geneve](../protocols/geneve/options/main.gewy). A remote port on ingress
is the source, not the overlay destination. Do not infer health or tenant
identity from a matching header.

For [RDP, SMB and S3](dsl-reference.md#rdp-smb-and-s3-observations),
use the packaged TCP message predicates, not single-byte flags or an HTTP
method prefix. Preserve both directions. An RDP disconnect is not a user
decision, an SMB command is not share access and an S3 status can be an error.

For [Kerberos and RADIUS](dsl-reference.md#kerberos-and-radius-observations),
use [AS errors](../protocols/kerberos/as-error/main.gewy) or
[Access-Challenge](../protocols/radius/challenge/main.gewy) as paired
UDP examples. Do not infer a final login result from an error or a
challenge. A response stage need not qualify the exchange.

For [HTTPS, WebSocket and HY2](dsl-reference.md#https-websocket-and-hy2-observations),
use [ClientHello](../protocols/https/connect/main.gewy) to show an HTTP
offer, not negotiation. Pair [WebSocket upgrade](../protocols/websocket/upgrade/main.gewy)
by challenge. [HY2](../protocols/hy2/auth/main.gewy) requires prepared,
redacted QUIC headers. Never substitute a port or generic STREAM tag.

For [IMAP, SIP and Syslog](dsl-reference.md#imap-sip-and-syslog-observations),
use [SELECT](../protocols/imap/select/main.gewy) for tagged TCP replies,
[INVITE](../protocols/sip/invite/main.gewy) for matching UDP transactions,
or [Syslog TCP](../protocols/syslog/tcp/main.gewy) for a one-way frame.
Do not hard-code tags or infer a successful call from a response stage.
Keep the TLS header candidate separate from log messages.

For [UDP message fixtures](protocol-capability-map.md#udp-message-evidence),
use [udp_message_observed](dsl-reference.md#udp-message-observations).
Start with [CoAP GET](../protocols/coap/get/main.gewy),
[SSDP discovery](../protocols/ssdp/discovery/main.gewy) or
[TFTP read](../protocols/tftp/read/main.gewy). A reply stage is not an
exchange. Do not assume a TFTP response comes from port 69.

For [IPsec, WireGuard and SOCKS5](protocol-capability-map.md#security-and-proxy-evidence),
use [native AH](../protocols/ipsec/ah/main.gewy) and
[WireGuard handshake](../protocols/wireguard/handshake/main.gewy) as
tunnel examples. Keep both index-bearing directions non-deduplicating.
For [SOCKS5](../protocols/socks5/session/main.gewy), use
[socks5_frame_observed](dsl-reference.md#socks5-frame-observations)
instead of a two-byte prefix. Never use real credentials in fixtures.

For [tunnel session fixtures](protocol-capability-map.md#tunnel-session-evidence),
keep [GTP-U Echo](../protocols/gtpu/echo/main.gewy) retries and mismatched
replies visible. Do not deduplicate by direction. Use the distinct
[L2TP session](../protocols/l2tp/session/main.gewy) and
[PPTP data](../protocols/pptp/data/main.gewy) predicates instead of
inferring a session from a control flag, cookie or IP protocol number.

For [routing fixtures](protocol-capability-map.md#routing-message-evidence),
use [routing_packet_observed](dsl-reference.md#routing-packet-observations).
Start from [BGP OPEN](../protocols/bgp/open/main.gewy),
[OSPF Hello](../protocols/ospf/hello/main.gewy) or
[RIP unreachable](../protocols/rip/unreachable/main.gewy). Do not substitute
a socket state, type byte or low metric byte for a complete message.

For [link and ICMP fixtures](protocol-capability-map.md#link-and-icmp-evidence),
use [control_packet_observed](dsl-reference.md#control-packet-observations)
without a port. Follow the [Echo package](../protocols/icmp/echo/main.gewy):
do not deduplicate request or reply stages before pairing. A route, a type
byte or two unrelated stages cannot establish an exchange.

For [RPC fixtures](protocol-capability-map.md#rpc-and-stream-evidence), start
from the [call package](../protocols/grpc/call/main.gewy) and use
`rpc_frame_observed` with `"0..512"` sampling. A frame candidate is not an
exchange. Never infer an RPC from a frame type byte, an OTLP rejection
from END_STREAM flags, or HTTP/3 from a QUIC STREAM tag alone.

For GraphQL, a POST path is not enough. Use e.g.
`graphql_request_observed:remote:4000:query_post:/graphql` and declare
`sample_payload_offsets` as `"0..256"`. The
[query template](../protocols/graphql/query/main.gewy) separates GET from
JSON POST. Never infer an operation from a word in variables or from a
WebSocket upgrade. Sampled packet bytes are not redacted.

For an HTTP/1 endpoint candidate use a method **and** path, for example
`http_request_observed:remote:8500:GET:/v1/kv/**`. Follow the
[KV template](../protocols/consul/kv/main.gewy) for sampling offsets 0-127.
Require an aligned complete request line. Do not infer an operation from a
TLS record, a port, a bare method or a response prefix. Use separate evidence
for success. See the [predicate reference](dsl-reference.md) for path limits.

For RTSP response candidates, use the reference's bounded
`rtsp_response_observed:remote:rtsp:<kind>` vocabulary, not fixed offsets for
header names or a bare `200` match. Check the collector's payload coverage;
these candidates do not prove request correlation or media delivery.

For SNMP read candidates, use `snmp_pdu_observed:remote:snmp:<kind>` with
`get`, `get_next`, `get_bulk`, or `response`. Never assume byte 13 is the PDU:
community and BER length widths vary. Complete samples are bounded to 128 bytes;
sparse samples are unsupported, not guessed. A response is shared by all read
operations and may contain errors/exceptions, so it proves neither correlation
nor successful object access. Do not apply this community predicate to v3.

For NTP use `ntp_message_observed:remote:ntp:<request|response|time_reply>`.
Version 3/4 bits never establish query versus synchronization intent. A generic
response can report unsynchronised state or KoD; even `time_reply` is only a
base-header candidate, not successful clock adjustment, accuracy, origin
correlation or NTS/MAC authentication. Require all 48 base-header sample bytes.

For modern STUN Binding use `stun_binding_observed:remote:stun:<request|response|error>`.
Two type bytes alone are not a message: require a complete bounded envelope,
magic cookie and framed attributes. Binding error includes protocol errors such
as unknown attributes, not only access denial. Candidate fields do not establish
authenticated peers, transaction correlation, public NAT traversal or TURN relay.

Custom operation, model, module, and phase ids are allowed where their
respective reference sections say so. Custom pipeline steps and built-in
fragment ids are not allowed.

## Legacy Input Boundary

The parser may accept syntax outside the canonical standard for migration.
Never emit those forms and never infer style from parser acceptance. When old
input must be converted, use [the migration guide](gewylang-migration.md).

## Validation Loop

From the repository root, replace `path/to/main.gewy` with the entry file.
For a [lean build](../README.md#run-it-locally) the commands below use the
same binaries as the [agent guide](gewylang-agent.md).

```bash
./target/lean/gewyc findings path/to/main.gewy --json
./target/lean/gewyc envelope path/to/main.gewy --json
```

1. During edits use the small `gewyc.findings` report. Inspect
   `payload.findings[]` even on exit code 0. For an error, repair the first
   cause before evaluating downstream messages. Rerun on the same entry.
2. Before claiming a clean compile, check `gewyc.envelope`:
   `payload.status.has_binding` and `has_diagnostics` must be true and
   `payload.status.finding_count` must be zero. A tool failure, absent
   field or unreadable JSON is not a clean result. Keep just this status
   in the model context unless investigating a specific surface.
3. To test behavior on macOS or Linux, use
   `./target/lean/gewyvern --dsl path/to/main.gewy --log-file /dev/null --summary-only --json`
   and label the built-in input as synthetic. The runtime uses root fields,
   **not** the [compiler wrapper](gewyc-json.md#json-wrapper). For the
   retained stages or `protocol_ir`, omit `--summary-only`. Report what
   changed versus a control and which expectations were not tested.

For deeper inspection choose **one** extra command, not every report:

| Question | Arguments after `./target/lean/gewyc` |
| --- | --- |
| Which line failed? | `explain path/to/main.gewy` |
| What did `include` or `use` expand? | `frontend path/to/main.gewy --focus graph` |
| Which fragments and parameters did I select? | `binding path/to/main.gewy --json` |
| What did the analysis model retain? | `ir path/to/main.gewy --json` |
| Did a predicate change? | `ir path/to/main.gewy --predicates --against baseline.gewy` (not a full IR diff) |

### Repair By Code

For `gewyc findings FILE --json`, branch on `payload.findings[].code`, not
the English message. Use `stage`, `line` and `column` when available.

| Finding code | Repair action |
| --- | --- |
| `GEWYC-PARSE-UNKNOWN-PIPELINE-STEP` | Replace the step with one from the Pipeline Steps table. |
| `GEWYC-PARSE-UNKNOWN-PIPELINE-FUNCTION` | Declare or include the named function before `use`. |
| `GEWYC-PARSE-UNKNOWN-PARAMETER-KIND` | Use one of `atom`, `bool`, `u64`, `predicate`, `narrative`, `stage`, `key_event`, or `phase`. |
| `GEWYC-PARSE-PARAMETER-KIND-CONFLICT` | Align the annotation with every use-site, or split the parameter. |
| `GEWYC-PARSE-ARGUMENT-TYPE-MISMATCH` | Supply a value from the parameter's reported value family. |
| `GEWYC-PARSE-UNKNOWN-PLACEHOLDER` | Replace `$name` with a reported in-scope parameter or local binding. |
| `GEWYC-PARSE-INVALID-PLACEHOLDER` | Replace braced or malformed syntax with one complete `$name` placeholder. |
| `GEWYC-PARSE-INVALID-LITERAL` | Use an atom, quoted string, boolean, unsigned decimal integer, or `$name`. |
| `GEWYC-PARSE-STRING-INTERPOLATION` | Move `$name` outside the quoted string and pass it as a standalone value. |
| `GEWYC-PARSE-UNCLOSED-PLACEHOLDER` | Remove the incomplete braced form and use `$name`. |
| `GEWYC-PARSE-PLACEHOLDER-EXPANSION-LIMIT` | Break the reported transitive placeholder chain into concrete values. |
| `GEWYC-PARSE-UNKNOWN-NAMED-ARGUMENT` | Use a parameter name from the function signature. |
| `GEWYC-PARSE-DUPLICATE-ARGUMENT` | Supply each function parameter exactly once. |
| `GEWYC-PARSE-ARGUMENT-ORDER` | Move every positional argument before the first named argument. |
| `GEWYC-PARSE-FUNCTION-ARITY` | Add or remove arguments to match the reported function signature. |
| `GEWYC-PARSE-INVALID-FUNCTION-SIGNATURE` | Rebuild every `fn` declaration as `fn name(params) =`; never omit the final `=`. |
| `GEWYC-PARSE-INVALID-FUNCTION-NAME` | Use an ASCII identifier beginning with a letter or `_`. |
| `GEWYC-PARSE-INVALID-ATOM` | Use `:identifier` or a dot-separated identifier path with no whitespace or empty segments. |
| `GEWYC-PARSE-INVALID-KEYWORD-NAME` | Replace the field name with one bare identifier before checking whether that field is supported. |
| `GEWYC-PARSE-DUPLICATE-FUNCTION` | Rename or remove one function declaration; includes may not redefine functions. |
| `GEWYC-PARSE-DUPLICATE-PARAMETER` | Keep each parameter name once in the function signature. |
| `GEWYC-PARSE-DUPLICATE-LOCAL-BINDING` | Rename or remove the repeated local `let` binding. |
| `GEWYC-PARSE-INVALID-PARAMETER-ORDER` | Move every required parameter before parameters with defaults. |
| `GEWYC-PARSE-MISSING-PARAMETER-DEFAULT` | Add a value after `=`, or remove `=`. |
| `GEWYC-PARSE-INVALID-PARAMETER-NAME` | Use a bare ASCII identifier beginning with a letter or `_`; never prefix parameter or `let` names with `:`. |
| `GEWYC-PARSE-UNCLOSED-STRING` | Close the reported string with `"`; use `\"` for an embedded quote. |
| `GEWYC-PARSE-INVALID-STRING-ESCAPE` | Replace the escape with one of `\"`, `\\`, `\n`, `\r`, or `\t`. |
| `GEWYC-PARSE-INVALID-STRING-CHARACTER` | Replace the raw control character with `\t`, `\n`, or `\r`, or remove it. |
| `GEWYC-PARSE-INVALID-LET-BINDING` | Rebuild the local binding as `let name = value`. |
| `GEWYC-PARSE-INVALID-PIPELINE-CALL` | Close the call and keep one complete pipeline call on the line. |
| `GEWYC-PARSE-UNKNOWN-RULE-FIELD` | Replace the field with a documented rule field or alias. |
| `GEWYC-PARSE-DUPLICATE-RULE-FIELD` | Keep only one canonical field or alias per rule value. |
| `GEWYC-PARSE-DUPLICATE-WINDOW-FIELD` | Keep exactly one `duration_ms` and one `lateness_ms` field. |
| `GEWYC-PARSE-UNKNOWN-WINDOW-FIELD` | Remove the field or replace it with `duration_ms` or `lateness_ms`. |
| `GEWYC-PARSE-UNKNOWN-REASON-PROFILE` | Select a reason profile from the protocol registry. |
| `GEWYC-PARSE-UNKNOWN-STAGE` | Replace the stage with a registered signal kind, or use `none` where allowed. |
| `GEWYC-PARSE-UNKNOWN-KEY-EVENT` | Replace the key event with a registered signal kind, or use `none`. |
| `GEWYC-PARSE-UNKNOWN-EVIDENCE-FACT-KIND` | Select a fact kind from the protocol registry. |
| `GEWYC-PARSE-UNKNOWN-EVIDENCE-TIER` | Use `core_requirement` or `optional_enhancement`. |
| `GEWYC-PARSE-INVALID-FRAGMENT-PARAM-TARGET` | Rewrite the target as `fragment_id.parameter_key`. |
| `GEWYC-PARSE-UNKNOWN-WINDOW-PROFILE` | Use `default_5s`, or provide both `duration_ms` and `lateness_ms`. |
| `GEWYC-PARSE-INVALID-BOOLEAN` | Replace the value with the unquoted literal `true` or `false`. |
| `GEWYC-PARSE-INVALID-INTEGER` | Replace the value with a non-negative decimal integer in range. |
| `GEWYC-PARSE-INVALID-STEP-ARITY` | Match the argument count stated by the finding for that pipeline step. |
| `GEWYC-PARSE-MALFORMED-ARGUMENT` | Rewrite the argument as `name: value` and ensure the value is present. |
| `GEWYC-PARSE-EMPTY-ARGUMENT` | Remove the extra comma or provide the missing argument. |
| `GEWYC-PARSE-UNCLOSED-BLOCK-COMMENT` | Add the closing `*/` after the block comment. |
| `GEWYC-PARSE-MULTIPLE-ASSIGNMENT-SEPARATORS` | Quote the value if `=` is data, or remove the extra assignment separator. |
| `GEWYC-PARSE-RULE-PHASE-WITHOUT-MODULE` | Add `module: value`, or remove `phase`. |
| `GEWYC-PARSE-MISSING-TEMPLATE-HEAD` | Add exactly one `template` head to the entry pipeline. |
| `GEWYC-PARSE-INVALID-TEMPLATE-HEAD` | Rebuild the declaration as `template :identifier` with exactly one value. |
| `GEWYC-PARSE-SOURCE-TOO-LARGE` | Split the source into smaller package files, each no larger than 256 KiB. |
| `GEWYC-PARSE-DUPLICATE-TEMPLATE-HEAD` | Keep one entry-level `template` head; included modules must not declare one. |
| `GEWYC-PARSE-MISSING-PIPELINE-PREFIX` | Prefix each step after the template with `|>`. |
| `GEWYC-PARSE-INCLUDE-CYCLE` | Remove one include edge from the reported cycle. |
| `GEWYC-PARSE-USE-CYCLE` | Remove one function `use` edge from the reported cycle. |
| `GEWYC-PARSE-UNKNOWN-PACKAGE-SOURCE` | Declare the source in `gewy.pkg`, or correct its name. |
| `GEWYC-PARSE-INVALID-SOURCE-DEPENDENCY` | Rewrite it as `source:<name>/<package>`. |
| `GEWYC-PARSE-INCLUDE-ESCAPES-PACKAGE` | Move the file under the package or dependency root and include that path. |
| `GEWYC-PARSE-UNRESOLVED-INCLUDE` | Resolve includes through a filesystem-backed package entry before lowering. |
| `GEWYC-PARSE-UNSUPPORTED-SYNTAX` | Rewrite the input using the pipeline stable subset. |
| `GEWYC-PARSE-UNKNOWN-TRANSPORT-PROTOCOL` | Use `tcp`, `udp`, or a numeric IP protocol value. |
| `GEWYC-PARSE-UNKNOWN-PREDICATE` | Look up the exact [predicate](dsl-reference.md#predicates) and required fragments; do not invent a spelling. |
| `GEWYC-PARSE-MISSING-PREDICATE-QUALIFIER` | Add the qualifier named by the finding before regenerating the rule. |
| `GEWYC-PARSE-INVALID-PREDICATE-QUALIFIER` | Replace the reported qualifier with a valid port, type, width, or suffix value. |

Unknown future codes must remain fatal to generation; do not guess a repair
from message text and then claim successful validation.

## High-Value Failure Checklist

Before compilation, check:

- exactly one template head
- no pipeline call split across lines
- no positional argument after a named argument
- no missing `$` on function parameters or local bindings
- all `use` targets declared or included
- fragment parameters belong to the selected fragment
- rule predicates, signals, narratives, and booleans use valid value families
- TCP payload rules select both `tcp_state_fragment` and
  `tcp_packet_meta_fragment`
- UDP payload rules select `udp_packet_meta_fragment`
- process rules select `sock_lineage_fragment`
- route rules select `route_meta_fragment`

The compiler and planner remain the authority when these heuristics disagree.

## Source Priority

When sources conflict, use this priority:

1. [the canonical style standard](gewylang-style.md), compiler behavior, and tests
2. this guide and [the EBNF](gewylang.ebnf)
3. [syntax guide](dsl-syntax.md) and [vocabulary reference](dsl-reference.md)
4. package tutorial and examples
5. migration inputs only when conversion is the task; never use them as
   generation authority

For deeper context, continue with [the GewyLang module](modules/gewylang.md).

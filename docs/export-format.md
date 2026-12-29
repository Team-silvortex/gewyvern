# Export Format

Use this page when you need the current `ExportBundle` contract shape.

This page is intentionally a narrow reference for:

- export bundle fields
- replay-relevant semantics
- stable top-level export structure

This page is not the best first stop for:

- the runtime diagnosis spine
- machine-facing latest API fields
- a first explanation of how `gewyvern` reasons about failures

For those, use:

- [docs/book/reference-diagnosis-spine.md](book/reference-diagnosis-spine.md)
- [docs/machine-contract.md](machine-contract.md)
- [docs/system.md](system.md)

The export format is designed for deterministic replay, not for generic
analytics ingestion.

## Goal

The export JSON must contain enough information to recompute L1 reason results
offline and preserve the materialized runtime view seen by the debugger.

At minimum this means exporting:

- all physical facts
- fragment inventory
- attach plan
- attach report
- window parameters
- reason profile id
- reason profile model
- materialized transport/program flow state

## Top-Level Shape

The current top-level object contains:

- `template_id`
- `fragment_inventory`
- `attach_plan`
- `attach_report`
- `binding_diagnostics`
- `attach_failure_summary`
- `debug_summary`
- `window_profile`
- `reason_profile_id`
- `reason_profile`
- `fragment_params`
- `evidence_overrides`
- `facts`
- `rejected_facts`
- `rejected_fact_summary`
- `flows`
- `program_flows`
- `program_timing` (optional, only when declared)
- `reasons`

## Field Notes

### `template_id`

String id of the template used to start the session.

Example:

```json
"template_id": "handshake_debug"
```

### `fragment_inventory`

Ordered list of fragments included in the session.

Each item contains:

- `id`
- `version`

Example:

```json
{
  "id": "tcp_state_fragment",
  "version": 1
}
```

### `attach_plan`

Read-only runtime IR snapshot for the session.

It contains:

- `fragments`
- `hook_graph`
- `fact_graph`
- `dependency_graph`
- `coverage`

#### `attach_plan.fragments`

Each fragment descriptor currently exports:

- `id`
- `version`
- `hookpoints`
- `emits`
- `requires`
- `maps`
- `capabilities`

#### `attach_plan.coverage`

Coverage is exported as:

- `required`
- `covered`
- `missing`

This is used to prove that fragment requirements were satisfied at plan time.

### `attach_report`

Operational summary produced from the plan.

It contains:

- `fragments_loaded`
- `hookpoints_attached`
- `hookpoints_failed`
- `required_fact_kinds_coverage`
- `ringbuf_stats`

`hookpoints_failed` is part of the stable shape because attach outcomes are now
first-class runtime inputs. Loader results can affect both debug output and
fact-ingest gating.

### `binding_diagnostics`

Planner/debug view for the compiled binding.

It currently exports diagnostics for:

- `program_model`
- `reason_model`

Each model diagnostic contains per-rule entries with:

- `rule_index`
- `tier`
- `required_facts`
- `supporting_fragments`
- `missing_facts`
- `supported`

Current `tier` values:

- `core_requirement`
- `optional_enhancement`
- `unsupported`

This field exists to explain why a binding was accepted, degraded, or rejected
against the current fragment inventory.

### `attach_failure_summary`

Aggregated debug view over `attach_report.hookpoints_failed`.

Each item groups failures by:

- `hookpoint_kind`

Current kind values:

- `tracepoint`
- `kprobe`
- `tc_ingress`
- `tc_egress`
- `unknown`

And exports:

- `count`

### `debug_summary`

Small operational overview intended for CLI and UI surfaces.

Current exported fields:

- `fragments_loaded`
- `hookpoints_failed`
- `accepted_facts`
- `rejected_facts`
- `flows`
- `program_flows`
- `program_findings`
- `module_findings`
- `reasons`
- `degraded`

`degraded` reports loader failures, runtime fact rejections or incomplete
capture. Replay never clears a recorded degradation. Result counts describe
the materialized vectors, not an independent source of evidence.

### `window_profile`

Current exported fields:

- `id`
- `duration_ms`
- `lateness_ms`

Example:

```json
{
  "id": "default_5s",
  "duration_ms": 5000,
  "lateness_ms": 200
}
```

### `reason_profile_id`

String id of the active reason profile.

Current built-in value:

- `handshake_l1`
- `udp_datagram_l1`

### `reason_profile`

Stable export of the active reason profile.

### `fragment_params`

Per-fragment parameter bindings compiled from the `.gewy` file or attached
directly to a `TemplateBinding`.

The runtime compares packet length against the full unsigned `min_len`
fragment parameter. A minimum greater than the largest representable packet
length excludes all packets; it does not wrap to a smaller minimum.

### `evidence_overrides`

Template-local rule-tier overrides keyed by fact kind.

Example:

```json
{
  "sock_lineage": "core_requirement",
  "packet_meta": "optional_enhancement"
}
```

These do not mutate fragment descriptors or eBPF behavior. They preserve how
the originating binding reinterpreted evidence priority for planner
diagnostics, and replay keeps them stable.

Built-in profiles currently serialize as a string id.

Declarative profiles serialize as an object containing:

- `id`
- `kind`
- `rules`

This field exists so export replay can preserve DSL-defined reason semantics,
not only built-in profile ids.

### `facts`

Physical fact envelopes in session order.

When a session has been frozen, only facts inside the active window
(`window end - duration_ms` through `window end`) plus the late-arrival cutoff
(`window end + lateness_ms`) are exported.

Each fact includes:

- `id`
- `ts_ms`
- `cpu`
- `ifindex`
- `session`
- `fragment_id`
- `kind`

The `kind` object contains a `tag` plus fact-specific fields.

Current fact tags:

- `tcp_state`
- `packet_meta`
- `route_decision`
- `sock_lineage`
- `drop_action`
- `attach_scope`

### `rejected_facts`

Audit list for facts that were observed by the runtime input path but rejected
before materialization.

Current exported fields:

- `id`
- `fragment_id`
- `reason`

Current reason values:

- `fragment_not_loaded`
- `filtered_by_fragment_param`
- `before_window_start`
- `after_lateness_cutoff`

Window-policy drops are loss-accounted rather than silent. Facts earlier than
the active window are reported as `before_window_start`; facts later than the
window's configured lateness allowance are reported as
`after_lateness_cutoff`. Neither class participates in reconstructed flows.

### `rejected_fact_summary`

Aggregated debug view over `rejected_facts`.

Each item groups drops by:

- `fragment_id`
- `reason`

And exports:

- `count`

This summary is redundant with the raw audit list, but it makes attach/debug
triage much easier because callers can immediately see which fragment is being
dropped most often without scanning every rejected fact.

### `flows`

Materialized transport flow snapshots generated by runtime reconstruction.

Each flow currently exports:

- `id`
- `lifecycle`
- `path`
- `process`
- `evidence`
- `confidence`
- `fragment_sources`

`confidence` is encoded in integer thousandths, capped at 1000. Reconstruction
adds the evidence weights in those same units before converting to the in-memory
score, so repeated replay does not introduce floating-point drift.

`fragment_sources` is important for auditability. It records which fragments
contributed evidence to the flow.

### `program_flows`

Higher-level flows intended to model the program's network functionality rather
than only transport-level activity.

Each program flow currently exports:

- `id`
- `process`
- `operation`
- `transport_flows`
- `stages`
- `outcome` (optional, only for a completed unpartitioned [branch](dsl-reference.md#conditional-paths))
- `partitions` (only for [partitioned branches](dsl-reference.md#partitioned-branches))
- `narrative`

For example, `"outcome":{"terminal":"server_error","stages":[1,3]}` refers
to the second and fourth elements of this flow's `stages`, **not** fact IDs.
Indices are strictly increasing, refer to distinct observations and exclude
skipped optional phases. Only the first unambiguous terminal is recorded.
The full stage list, including later observations, is retained. A missing
outcome does not imply failure. Replay preserves the recorded path and
checks its references; it does not rerun the original program. An outcome
is not proof of a protocol operation: check `protocol_ir` separately.

Partitioned flows use `partitions` **instead of** `outcome`. Its `outcomes`
array holds up to 64 paths in completion order, each with its own original
stage indices. For example, `[1,2]` may precede `[0,3]`. No two paths can
claim the same fact. The array may be empty. `partitions.truncated` reports
incomplete coverage even without timing. Keys are not serialized in this
object. Raw facts remain subject to their own sampling policy.

With [bounded repeats](dsl-reference.md#bounded-repeats), `outcome.repeats`
lists blocks in path order. Each has `phases`, inclusive `min` and `max`,
and observed `iterations` (including zero when skipped). `stages` still lists
each occurrence separately, in increasing fact order. Replay checks that the
declared blocks explain the actual repeated names and counts. Ordinary paths
omit `repeats`.

Current built-in `operation` values are:

- `connect_flow`
- `datagram_exchange`
- `unknown`

Templates may also export custom operation ids. Callers should therefore treat
`operation` as an extensible string surface rather than a closed public enum.

This layer is driven by the template's embedded `program_model`, which is the
current IR-like rule surface for reconstructing program behavior from fragment
evidence.

### `program_timing`

Optional [GewyLang timing](dsl-reference.md#event-time-measurement) for this
retained window. Aggregation spans program flows **after** each flow has
been matched separately. No keys, payloads or raw timestamp arrays are
included. PID filtering drops a summary if it removes facts or flows.
JSON replay preserves the original summary; it does not re-time the
millisecond-serialized facts against today's clock.

Single-target `--summary-only --json` includes the same `program_timing`
object as the full JSON export, without the underlying facts. The text
summary shows counts and available total percentiles. For branches and
multi-result transactions it reports `percentiles=per_terminal` rather
than pooling different paths.

- `timeout_ms` is the program threshold. `frozen` means the host supplied an
  event-time horizon, not that the network was lossless.
- `completed` counts unambiguous timed paths. `late` is the subset whose total
  exceeds the threshold. Both on-time and late completions enter distributions.
- `pending` counts unmatched starts not yet past the deadline, including
  unfrozen analysis. `timed_out` means no matching completion **observed**
  by the threshold at this snapshot, not proof of remote failure.
- `ambiguous` and `coalesced` count overlapping keys excluded from both
  single-attempt latency and timeout attribution. `invalid_clock` counts
  paths with unusable timestamps, not zero-latency samples.
- `total` and each `transitions[]` entry's `elapsed` use raw sample count
  `samples`, `min_ns`, `p50_ns`, `p95_ns`, `p99_ns`, and `max_ns`.
  Each transition names its `from` and `to` phases. Durations come from
  complete paths, not sums of percentiles. Percentiles use ascending nearest
  rank. Empty distributions are null. Nanoseconds are units, not a guarantee
  of clock precision.
- `truncated` means the matcher could not finish or the shared 65,536-value
  budget for totals plus transitions was exceeded. Counts can be partial;
  all distributions are null rather than biased prefix statistics.
  On transaction overflow (a new key beyond 64), the default `:stop` keeps
  earlier completions but stops matching this flow. With `overflow: :drain_known`
  (used by CoAP), only new admissions stop for this flow. The matcher still
  processes repeats and replies for admitted keys. A freed slot is not
  reused after overflow: a new start might be a retry of a dropped request.

#### Reply Statistics

Timed [multi-result transactions](dsl-reference.md#transaction-replies)
add `program_timing.replies`. Top-level `total` is null and `transitions`
is empty. The text summary lists observed pairs; JSON includes unused pairs.

- `replies.terminals[]` is sorted by `(request, reply)`, not by reply alone.
  Each row names its `action`, effective `timeout_ms`, timed match count
  `observed`, strictly over-threshold subset `late`, and its own `total`
  distribution. All rows share one sample budget. An empty or truncated
  row has a null distribution.
- Top-level `completed` and `late` sum only `complete` rows.
  `replies.consumed` and `replies.consumed_late` sum only `consume` rows.
  Both retire the request once. An extra reply without a new request
  contributes nothing. The counters describe observable envelopes, not
  authentication results or the number of exported protocol flows.
- `replies.waits` maps each request name with unresolved waits to its
  `pending` and `timed_out` counts. These sum to the top-level wait counts.
  Use the program timeout until a reply identifies a terminal. Ambiguous,
  coalesced and invalid-clock cases do not populate terminal distributions.

With [linked rounds](dsl-reference.md#following-transactions),
`replies.follow` names the rule (`request`, `reply`, `next_request`, `field`).
It contains no marker bytes, identifiers or payloads. This applies to
the summary, not to raw packet facts in a full export.

- `linked` counts confirmed edges. `outcomes` counts the successor replies,
  including intermediate replies, and sums to `linked`. Neither count is
  added to `completed` or `consumed`.
- `max_rounds` is zero without links. Otherwise it is the longest confirmed
  chain, including its first round. Challenge, Challenge, Accept produces
  two links, three rounds and one successor of each reply kind.
- `ambiguous` counts disputed scoped markers, including conflicting claims,
  unchanged round IDs or reversed time. It is separate from overlapping
  single-round keys. `truncated` flags incomplete coverage; a marker-only
  overflow need not truncate the single-round distributions.

#### Chain Statistics

`program_timing.replies.follow.chains` is produced automatically for a
timed `follow` rule. An older snapshot without this object has **unknown**
chain timing. Replay does not manufacture samples from its link counts.

- `wait` measures the gap from the previous matched reply to the next
  request, one sample per confirmed link. This includes zero-length gaps
  and confirmed links within open or partial paths. It excludes the next
  request's own response time. It does not establish why the wait occurred.
- Each maximal path with at least one confirmed link is counted once.
  `completed` requires an observed start and a final reply pair different
  from the rule's source pair. `open` means a known start but the last
  confirmed round still ends in that source pair. `partial` means the start
  is missing or disputed, even if the last reply looks final. A standalone
  round belongs only to the single-round report.
- `terminals[reply].observed` counts completed chains ending in that reply;
  the sum is `chains.completed`. A consumed reply can end a chain. A selected
  intermediate reply cannot. Each terminal has separate `total` (first
  request to final reply) and `wait_total` (sum of gaps on that chain)
  distributions in nanoseconds. Calculate each value before ranking, never
  add percentiles. Neither metric reuses the single-round late threshold.
- Each link costs one raw value and each completed chain costs two more
  from the shared 65,536-value budget. Single-round samples have priority.
  On `follow.truncated`, all three chain distributions are null, not prefix
  percentiles. Chain counters remain visible but may be partial.

#### Chain Policy

`program_timing.replies.follow.chains.policy` is present only with explicit
[chain limits](dsl-reference.md#chain-limits). An absent policy is not
evidence of compliance. Each omitted limit is null.

- `pending` and `timed_out` count unresolved paths with a known start and
  an identifiable wait. A first matched continuation with a usable marker
  can already be waiting for request 2, even when `follow.linked` is zero.
  A frozen event horizon strictly past the chain deadline is required for
  `timed_out`. Admission lateness is not a clock. Missing or contested
  predecessor evidence does not justify a timeout.
- `late` counts completed chains whose final reply crossed the deadline.
  In a new snapshot that reply replaces the unresolved timeout, not the
  first observed breach location. It still contributes to terminal timing.
- `attributions[]` groups by `round` (one-based) and `phase`. Round N
  `await_request` is the gap before request N. `await_reply` is the time
  from request N until its response. Events at the deadline count as
  already observed. Only the first breach is charged. The two column sums
  match `late` and `timed_out` respectively.
- `over_limit` counts paths starting more than the configured `max_rounds`,
  at most once each. It can overlap a deadline breach. Do not confuse that
  configured bound with `follow.max_rounds`, the longest confirmed path.
  A missing later marker does not erase an observed excess round.

#### Chain Assertions

`program_timing.replies.follow.chains.assertions` exists only for an explicit
[assertion set](dsl-reference.md#chain-assertions). Absence means no assertion
result, not a pass. These are observations, not authentication decisions.

- `passed + failed = chains.completed`. Each complete chain counts once.
  `verdict` is `fail` if any such chain violates a check. Otherwise it is
  `unknown` for no complete chains, an unmatched continuation, open or partial
  paths, ambiguity, coalescing, invalid clocks or truncation. Only complete
  evidence with no violations yields `pass`.
- `allowed_terminals` and `expected_paths` are empty when unrestricted.
  Each path has `rounds`, `terminal` and `matched`; the first `rounds - 1`
  replies are `follow.reply`. With paths configured, the sum of matches plus
  `unexpected_path` equals `chains.completed`. A disallowed terminal increments
  `unexpected_terminal` even when the same chain already failed its path check.
- `total`, `wait` and `gap` are null or contain `limit_ms` and `exceeded`.
  They check end-to-end, cumulative waiting and maximum gap respectively.
  Counts are **chains** above each threshold, not events or percentile tests.
  Causes can overlap; do not sum them to compute failures. Unfinished chains
  are not charged a latency violation; use [chain policy](#chain-policy)
  for deadlines before the final reply.

#### Branch Statistics

Only timed branches add `program_timing.branches`. The window's `total`
is null and `transitions` is empty: there is no percentile across unrelated
terminals. The shared sample budget covers all terminal totals and edges.
A truncated branch report omits all edge samples and leaves every total null.

- `branches.terminals` maps each declared terminal to its counters, even if
  unused. `observed = completed + untimed + invalid_clock`. A single observed
  phase counts as `untimed`, not a sample of zero. `late` is a subset of
  `completed`. By default the first selected leaf closes its flow, including
  any losing socket cursors. With `partition`, completion closes only that
  path and other keys keep their waits. A conflicting key contributes once
  to `ambiguous`, not to timeouts.
- Each terminal's `total` measures the time from first to last observed
  phase. Its `transitions` group adjacent observed pairs by `from` and `to`.
  For `a, optional b, c`, skipping `b` contributes only to `a -> c`.
  Edge sample counts can differ from the terminal's completion count.
  Repeated edges, including self-transitions, contribute once per occurrence.
  A three-round path can supply three samples but only one completion.
- `branches.repeat_rejected` counts keys rejected for repeat order or bounds
  (omitted when zero). Rejection is not an observed terminal or timeout.
  The deadline always starts at the first observed stage, not the last round.
- `branches.field_missing` and `branches.comparison_missed` count skipped
  candidates on timed branches: a required field was unavailable or a
  comparison failed, respectively. Both are omitted when zero. These are
  not timeout counts. Neither timing nor outcomes serialize register values;
  the sampling policy of the original facts is unchanged.
- `branches.waits` maps a phase to `candidates`, `pending` and `timed_out`.
  No observed start means no wait. For an unresolved flow each active key
  contributes one wait after its last observed phase, or the last phase
  reached by the deadline if it expired. Each phase has a unique prefix.
  Only single-candidate waits also appear in that terminal's counters;
  shared waits are already included in window counts. Do not add them again.
- A later snapshot can replace a timeout with a late completion. A timeout
  is missing evidence at a deadline, not a synthetic failure terminal.
  Replay checks terminal and single-stage counts against recorded flow
  outcomes, and late counts against the threshold and duration range.

### `reasons`

Materialized reason chains generated from facts and flows.

Each reason currently exports:

- `id`
- `flow`
- `l0_facts`
- `l1`
- `l3`

The replay contract is that `reasons` must be recomputable from exported facts
and metadata.

## Replay Contract

Replay is valid only if:

1. export JSON can be parsed
2. the referenced reason profile exists
3. the referenced fragment ids exist in the local registry
4. replay can rebuild a compatible template/program model pairing
5. replayed facts produce the same materialized result

In the current code, replay works by:

1. validating complete UDP offload groups
2. rebuilding a template from export metadata and starting a fresh `RuntimeSession`
3. rechecking every accepted fact
4. restoring the rejected-fact audit only if no accepted fact was lost
5. rebuilding transport flows and reasons, retaining recorded program results

If a previously accepted fact is rejected (for example, its fragment is no
longer in the recorded inventory or the recorded `min_len` excludes it), replay
returns `ExportError::InvalidValue`, not a partial export with the old summary.
The original program is not embedded in the bundle. Replay retains the recorded
program flows, protocol IR, timing and findings rather than evaluating a
substitute program. It recomputes result counts and the rejected-fact summary.

Encoding keeps compact, key-sorted JSON and writes large arrays one row at a
time. Decoding materializes typed `facts` without retaining their full JSON
tree. The input string, typed records and other bundle fields still occupy
memory. This is not a streaming transport: malformed rows, invalid nesting or
trailing data fail the entire import.

The replay implementation must preserve:

- `flows`
- `program_flows`
- `reasons`
- `debug_summary` for consistent inputs, including historical attachment failures
- rejected-fact audit semantics

## Stability Notes

This format is still project-internal and versioned by repository evolution, not
by a public schema registry.

For now, when the export format changes:

1. add or update a test first
2. update this document
3. keep deterministic replay intact

## Companion References

- [docs/book/reference-diagnosis-spine.md](book/reference-diagnosis-spine.md)
  Exact meanings for the runtime diagnosis spine that sits above exported
  facts and flow state.
- [docs/machine-contract.md](machine-contract.md)
  Machine-facing latest API and additive sidecar context contract candidate.
- [docs/surface-stability.md](surface-stability.md)
  Stable versus intentionally evolving surfaces across CLI, API, and export.
- [docs/system.md](system.md)
  Broader compiler/runtime/export layering.

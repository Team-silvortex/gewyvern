# Leserpent read-only rules and visits

This is a Rust host for the independent, MIT-licensed
[LeseLang 0.5.1 source](https://github.com/Team-silvortex/leselang/tree/7e864cd7b05cdbe26a2fa516f19ab72f2d561539).
Its own Cargo workspace and [lock](Cargo.lock) keep the standalone VM out of
the product's compatibility graph while sharing the same language revision.
The private host package version is not the VM version. No sibling checkout, Node, sign-in
or running service is required. The legacy daemon VM does not execute these
rules. No automatic fallback interprets them as another language profile.

## Timeline Harness

**Since Gewyvern 2.9.6.** The [Hub and CLI walkthrough](../../LESERPENT.md#verify-a-timeline-readback)
uses a separate, local `leserpent.harness` profile. Build both from the
repository root:

```sh
cargo build --locked --profile lean -p leserpent-cli -p leserpentd
cargo build --locked --profile lean --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target
target/lean/leserpent-lese --harness-catalog
```

The catalog describes a capability, **not** a grant. In the manual
`harness-v1` path the local selection supplies just this named object:

```json
{"action":"observe","target":"timeline"}
```

1. **Review.** The Hub offers a card only for a rendered comparison.
   Its button (or the CLI flag) approves one visit. Neither a planner nor
   an old receipt may select a different window, refresh a connection,
   attach source code or increase the budget.
2. **Dispatch.** The owner sends a single `harness-v1` request over stdin
   with `schema_version: 1`, `card: "timeline"`, a fresh 32-hex-digit
   `visit_id`, the `proposal` and a scalar `value`. That value is the exact
   JSON text of the anonymous `timeline` only, including explicit nulls.
   The [host](src/harness.rs) admits a named proposal against that card.
   The fixed [Lese visit](src/harness/timeline.lese) resolves the one
   control and reads its versioned value. No model service, prompt, credentials,
   labels, raw event timestamps, paths, run IDs or write operations are needed.
3. **Verify.** The VM must return the actual string from the scripted
   observation. A Boolean, guessed constant, wrong target or missing read
   cannot stand in for it. The [CLI](../../crates/leserpent-protocol/src/saved_evidence/harness.rs)
   and [Hub](../leserpent-avalonia/src/Leserpent.Avalonia/TimelineHarness.cs)
   compare the returned visit, card, action, readback and budget to the
   approved request. The Hub also rechecks the [visible rows](../leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Timeline.cs)
   and discards results from replaced or cancelled views. A cancelled
   visit loses its right to update the UI immediately; it cannot yield
   the review slot until its outstanding call returns. A fresh comparison
   clears the previous receipt, even when the values are identical.

The private exchange is bounded to 4 KiB in each direction, a 1 KiB
scalar, two effects (`gui.find`, `gui.observe`), one observation, 10,000
Fuel and a three-second child deadline. No retries. The public
`lese_harness` summary omits the visit ID and duplicate readback. Only a
`verified` summary refers to the adjacent `timeline`; never send an entire
comparison with identifiers to a planner. `unverified` and `unavailable`
do not change the evidence. This does not attest the installed executable,
establish live authority, or implement general registered-object automation.

## Single-row proposals

The [Hub planner](../../LESERPENT.md#propose-one-timeline-read) is a
separate, optional protocol. The [.NET owner](../leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Planner.cs)
owns consent and the current view. The [Rust evaluator](src/harness/planner.rs)
is stateless: each call takes one JSON object on stdin. IDs correlate
messages; they are not proof of permission. Never forward the private
requests or responses wholesale to a model.

| Entry | Local input | Result |
| --- | --- | --- |
| `harness-card-v1` | `schema_version: 1`, fresh 32 lowercase hex `request_id`, anonymous timeline JSON string `value` | Capability card for currently available rows only. No measurements or source. |
| `harness-preflight-v1` | Same fields and the model's raw JSON string in `proposal` | Validate the AST and compile without a value or session. Only `ready` has a source and target. Empty source means `abstained`. |
| `harness-execute-v1` | Same as preflight plus approved `target` and distinct local `visit_id` | Revalidate, register just that row and run the approved source. The private receipt adds request ID, target and source to the usual visit evidence. |

The model receives instructions and the reviewed card, never `value` or
`visit_id`. Return exactly two strings. For example, use the actual card's
ID and only name a row it offers:

```json
{"request_id":"00112233445566778899aabbccddeeff","source":"fn main() = bind(row: gui.find(name: \"timeline.recorded\"), body: gui.observe(target: row, field: \"value\"))"}
```

The only alternative is to bind the observation to a second local and
return that local. No helpers, comments, hidden branches, constants in
place of a read, writes or extra observations. The source is printable
ASCII plus LF, no backslashes, at most 768 bytes. Proposal JSON is at
most 2 KiB. Card input is capped at 4 KiB; preflight and execution at
8 KiB each. The scalar and visit budgets above still apply.

The [desktop verifier](../leserpent-avalonia/src/Leserpent.Avalonia/TimelinePlanner.cs)
checks the visit against the same view and rendered controls. For
`timeline.recorded` it expects `relation:milliseconds`, for `timeline.clock`
the serialized clock bounds, and for `timeline.gap_a` or `timeline.gap_b`
the corresponding gap code. An unknown clock is not a readable estimate.
Only a matching local receipt confirms a read; a model reply never does.

**Continuing a review in the Hub (since 2.9.8).** The evaluator remains
stateless. The desktop checks the entire discovery response before offering
only the pending rows, in discovery order. The offer, preflight target,
preview and approved read must agree on that narrower scope. An empty
remainder cannot start a proposal. A separate **New full card** action
is available then. A model proposal always stops for its own approval.

[Continue checks](../../LESERPENT.md#continue-after-an-edit) instead
authorizes a bounded series of fixed local reads, one per outstanding
row on the selected display. Each uses fresh discovery, preflight,
request and visit IDs, and a checked single-row receipt. No pasted or
generated program enters this path. Failure stops the series. No row
receipt substitutes for `harness-v1`.

[Reopening a review](../../LESERPENT.md#continue-after-reopening) is a
desktop concern. There is no serialized Lese program, suspended evaluator,
restored approval or replay of a previous visit. The first new comparison
determines the work remaining before this host is asked to read a row.

## Hub card rules

Follow the [Hub walkthrough](../../LESERPENT.md#check-a-hub-card-with-lese).
The desktop chooses **one** card and runs one local `hub-check-v1` process
per check. It sends only the source, schema version and the five displayed
measurements. No daemon labels, addresses, credentials, filter terms or
runtime IDs cross this boundary. The rule cannot switch cards or refresh one.

Run `target/lean/leserpent-lese --hub-catalog` for the live registrations
and supported fields. This is the `leserpent.hub` **scalar** profile of
the standalone VM, not the general registered-object adapter. Only
`gui.read` is granted. A target is a per-check integer slot, not a native
object; `gui.observe` reads a single named field and returns text.

| Call | Result |
| --- | --- |
| `gui.list()` | The five semantic control names, independent of UI language |
| `gui.find(name: "topology_phase")` | Resolves one slot for this check |
| `gui.observe(target: slot, field: "value")` | Phase, revision, total or visible row count as text |
| `gui.observe(target: slot, field: "enabled")` | For `refresh` only: `"true"` or `"false"` |

`topology_phase` is `awaiting`, `loading`, `live`, `cached`, `retained` or
`unavailable`. Without a snapshot, `snapshot_revision` and `runtime_count`
are `"unknown"`, not zero. `visible_runtime_count` is the filtered preview
(0 to 6); the full snapshot is bounded at 4,096 runtimes. Decimal strings
preserve all 64 revision bits.

The [example](../../docs/examples/hub-live.lese) has a zero-argument boolean
`main`. A result needs at least one successful observation: listing or finding
alone is `no_reads`. Unknown slots and fields fail. GUI writes are denied
even in an untaken branch. The 16 KiB, 10,000 Fuel, 64 effect and three-second
limits apply per check. `passed` and `rejected` report `effects`, `observations`
and `fuel_remaining`; neither is an independent health check.

## Saved comparison rules

Follow the [GUI and CLI walkthrough](../../LESERPENT.md#check-a-comparison-with-lese).
For source builds the evaluator must sit beside the invoking `leserpent`
or `leserpentd`. To see the actual declarations, run
`target/lean/leserpent-lese --catalog` (JSON, profile `lese.operations`).
The only grant is `evidence.read`. Each program has a zero-argument
`main` returning a boolean. Bind reads before using them in a pure expression.

```lese
fn main() =
  bind(result: evidence.assessment(),
    body: eq(left: result, right: "overlapping_facts"))
```

See [a short-circuit check](../../docs/examples/dns-overlap.lese) for a branch
that compares two counts only when both observations have overlapping facts.
It does not correlate packets or prove delivery.

| Call | Result |
| --- | --- |
| `evidence.assessment()` | String: the original comparison assessment |
| `evidence.status(side: "left")` | String: that side's status, including `missing` |
| `evidence.received`, `evidence.retained`, `evidence.ring_dropped`, `evidence.userspace_dropped`, `evidence.decode_rejected` | Exact unsigned 64-bit cumulative counter |
| `evidence.fact_count`, `evidence.first_ms`, `evidence.last_ms` | Export count and timestamp bounds, not cumulative counters |
| `evidence.before_cutoff` | Boolean, defined only with a cutoff and known last timestamp |

All except `assessment` take exactly one named string, `side: "left"` or
`side: "right"`. Missing measurements are not zeros. Guard reads with
`choose` as needed. A raw status has no fact count or timestamps. An export
with no facts has count zero but no timestamps.

## Result and limits

The [Rust reader](../../crates/leserpent-protocol/src/saved_evidence/lese.rs)
sends only rule source and anonymous scalar measurements over stdin to
`check-v1`. No evidence path, alias, run identifier, scope, packet data,
inherited environment or daemon credentials are supplied. The evaluator
embeds the upstream compiler and VM, authorizes each request, charges the
host read and accepts its receipt. It cannot request a refresh or mutate a
target. Only one immutable comparison is available per process. As with the
daemon, install a trusted binary: this is not OS isolation of arbitrary
native executables.

- Use a regular UTF-8 rule file up to 16 KiB. One invocation has 10,000 Fuel,
  at most 64 reads and a three-second child I/O deadline.
- A completed `lese_check` reports `passed` or `rejected`, `reads` and
  `fuel_remaining`. Exit 0 requires both `overlapping_facts` and a pass;
  a gap or false result exits 3. Neither proves health.
- Exit 2 with a comparison means the rule could not be evaluated:
  `unreadable`, `unavailable`, `compile_error` (one-based line and column
  when available), `not_boolean`, `no_reads`, `read_failed` or `execution_error`.
  A constant is not evidence. Invalid CLI arguments exit 2 without comparing.
- Without a rule, the host is not invoked and there is no `lese_check` field.

## Verify from the repository root

```sh
cargo test --locked --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target --profile lean
cargo build --locked --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target --profile lean
cargo test --locked -p leserpent-cli --profile lean --test saved_evidence -- --include-ignored
```

With `LESERPENT_DAEMON_PATH` set to the corresponding absolute
`leserpentd` path, the desktop executable accepts
`--verify-saved-evidence-window docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json docs/examples/dns-overlap.lese`
to exercise the Hub controls, narrow layout, missing source, rule clearing
and single-row planning with an in-memory HTTP handler. No real provider
or API credentials are used by this probe.
Use `--verify-hub-lese` for the card editor, read-only policy, filtering,
retained snapshots, same-revision replacement and cross-card isolation.
These window checks use synthetic data and do not contact a live daemon.

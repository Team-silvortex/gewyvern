# Leserpent read-only rules

This is a Rust host for the independent, MIT-licensed
[LeseLang 0.5.1 source](https://github.com/Team-silvortex/leselang/tree/7e864cd7b05cdbe26a2fa516f19ab72f2d561539).
Its own Cargo workspace and [lock](Cargo.lock) keep the standalone VM out of
the product's compatibility graph while sharing the same language revision.
The private host package version is not the VM version. No sibling checkout, Node, sign-in
or running service is required. The legacy daemon VM does not execute these
rules. No automatic fallback interprets them as another language profile.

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
to exercise the Hub controls, narrow layout, missing source and rule clearing.
Use `--verify-hub-lese` for the card editor, read-only policy, filtering,
retained snapshots, same-revision replacement and cross-card isolation.
These window checks use synthetic data and do not contact a live daemon.

# Architecture Blueprint: Module Map

Use this page when you need the source-level architecture sheet for the
Gewyvern evidence plane. The cross-product authority and intent planes are
defined by [the canonical architecture blueprint](architecture-blueprint.md).
Use the [repository map](monorepo-stack.md) for all workspace crates, clients
and the current Leselang extraction boundary.

This page complements:

- [System architecture](architecture-blueprint.md)
- [System overview](system.md)
- [Module boundaries](module-boundaries.md)

Its job is to show:

- which source clusters exist today
- how they depend on each other
- which ones are policy layers versus substrate layers

## Role In The Shelf

Treat this page as the source-cluster blueprint.

Use it when you want:

- the dependency picture between entrypoints, reporting, diagnosis, runtime,
  compiler, registry, and export
- a module-cluster overview before dropping to file-by-file ownership rules

Then continue with:

- [Module boundaries](module-boundaries.md)
  for concrete file ownership rules
- [Runtime architecture](architecture.md)
  for runtime-pipeline internals

## Module Blueprint

```mermaid
flowchart TD
    CLI["main.rs / serve_runtime.rs"] --> REPORT["report_runtime / data_api / render_utils"]
    SAVED["main/evidence_cli: read-only CLI"] --> READERS["evidence: protocol readers"]
    READERS --> CODECS["bounded saved records / shared reply types"]
    CLI --> DIAG["diagnosis_runtime / external_analysis"]
    CLI --> CORE["runtime / flow / program / reason"]
    CLI --> COMP["dsl / gewyc / template / ir"]
    COMP --> REG["fragment / protocol_profiles"]
    REG --> CORE
    REPORT --> CORE
    CAPTURE["live_capture / packet_capture"] --> FACT["ledger: packet facts"]
    CORE --> FACT
    CORE --> EXPORT["export: protocol inference / bundle codecs"]
    REPORT --> DIAG
    REPORT --> EXPORT
    VALIDATE["validation_harness: catalog / target / evidence"] --> CORE
    VALIDATE --> EXPORT
```

Arrows describe the main consumer direction, not every Rust import or a promise
that the root crate is already physically split. Reporting consumes evidence;
the runtime does not call the renderer. Validation also consumes the product,
while its independent clients and packet checks remain separate test oracles.

## Source Clusters

### Entry And Lifecycle

- `src/main.rs`
- `src/serve_runtime.rs`

Responsibilities:

- CLI parsing
- mode selection
- service lifecycle
- top-level orchestration

These files should stay thin.

### Saved Evidence

The [CLI registry](../src/main/evidence_cli/mod.rs) runs before runtime
startup. Register a single-file reader with `report_reader!` rather than
copying file access, options, error codes or exit status handling. DNS has
separate inputs. The [text preview](../src/main/evidence_cli/preview.rs)
selects examples by priority and quota; it never limits JSON or changes the
[library assessment](../src/evidence.rs).

Choose a [report path](../src/evidence/framed/report.rs) by what the input
actually proves, not by the protocol name:

| Input | Path | Protocol responsibility |
| --- | --- | --- |
| Saved socket observations | `Report::captured` | Check frame semantics and count observed work. Never infer an exchange summary. |
| Ordered, connection-local trace | `Report::trace` | Interpret each connection and finalize its request summary, as in [SMTP](../src/evidence/smtp/exchange.rs). |
| Explicit cross-connection evidence | `Report::correlated` | Resolve the whole timeline before marking gaps on earlier rows, as in [MQTT](../src/evidence/mqtt/exchange.rs). |

Reuse [bounded named records](../src/export/observations.rs) and the
[framed input checks](../src/evidence/framed.rs). Use `Events<E>` for
event-only rows and `map_events` for one-to-one projections; invalid input
must keep its original connection and event indexes. Omitted fields are not
explicit nulls. [TCP metadata](../src/evidence/tcp.rs) belongs to captures,
not to independent traces. A pending request can be a diagnosis gap without
making the capture incomplete. An upper layer inherits transport gaps, not
transport success.

For event-driven readers, start with the [saved evidence bindings](gewylang-contract.md#saved-evidence-host).
Declare the event vocabulary, states, effects and counters next to the rules.
The [build adapter](../build.rs) asks the independent compiler for Rust types
and increments. Do not mirror them in handwritten Rust. The host still
validates input fields, maintains indexes and computes weighted totals.
The [ordered prefix](../src/evidence/framed/ordered.rs) is a cursor, not
a universal FIFO. Choose the association model supported by the input:

| Rules | Evidence needed to associate |
| --- | --- |
| [SMTP](../src/evidence/smtp/submission.gewy) | A complete reply group or a confirmed anchor. Unconfirmed turns stay provisional. |
| [Redis RESP2](../src/evidence/redis/serial.gewy) | An exact, isolated sample for every frame on a measured socket. No inferred links for a batch. |
| [Memcached](../src/evidence/memcached/binary.gewy) | A unique connection-local tag and operation. Only a matched marker can bound earlier silence. |
| [MQTT](../src/evidence/mqtt/delivery.gewy) | A directional packet ID and an explicit session timeline, not a positional match. |

An offline reader may reuse a collector's metadata types, never its attachment
or service lifecycle. Check the [CLI contract](../tests/machine_error_contract_tdd/evidence_cli.rs)
and [saved examples](cli-recipes.md#read-saved-reports) in both text and JSON.

### Reporting And API

- `src/report_runtime.rs`
- `src/data_api.rs`
- `src/render_utils.rs`

Responsibilities:

- output shaping
- snapshot serialization
- latest-state read surfaces

These files should not invent new diagnosis policy.

### Diagnosis Policy

- `src/diagnosis_runtime.rs`
- `src/external_analysis.rs`

Responsibilities:

- competing hypotheses
- confidence shaping
- conservative reduction
- additive augmentation merge

These files should interpret evidence, not collect it.

### Runtime Substrate

- `src/runtime.rs`
- `src/flow.rs`
- `src/program.rs`
- `src/reason.rs`
- `src/loader.rs`
- `src/http.rs`
- `src/socket_input.rs`

Responsibilities:

- ingest
- materialization
- transport reconstruction
- higher-level program posture
- bounded fact handling

These files are the heart of the runtime engine.

### Field Validation

- `src/bin/gewyvern_validate.rs`
- `src/validation_harness/`

The native validator is an explicit development/operator entry, not a second
runtime. Protocol breadth keeps campaign orchestration, static fixture policy,
target lifecycle and independent evidence verification separate. See the
[ownership table](module-boundaries.md#field-validation-is-a-consumer) before
adding a new protocol. This is an internal source boundary, not a new public
crate, report version or promotion of protocol maturity.

### Compiler And IR

- `crates/gewylang-contract/`
- `crates/gewylang-syntax/`
- `crates/gewylang-compiler/`
- `crates/gewylang-ir/`
- `src/dsl.rs`
- `src/gewyc.rs`
- `src/ir.rs`
- `src/template.rs`
- `crates/gewyc/src/main.rs`

Responsibilities:

- source parsing
- package resolution
- staged reports
- focused IR review
- binding validation

The language crates own product-independent syntax, lowering and compiler-stage
exchange. `src/dsl/` and `src/gewyc/` implement Gewyvern semantic/projection hosts;
`src/ir.rs` and `src/template.rs` own product runtime structures. Do not put a
second parser in a runtime adapter or confuse runtime predicates with the
portable compiler IR. These boundaries own how author intent becomes
runtime-ready structure.

### Registry And Protocol Surface

- `src/fragment.rs`
- `src/protocol_profiles.rs`
- `src/protocol_profiles/`

Responsibilities:

- fragment inventory
- protocol family registry
- aliases
- shelves
- built-in protocol/package resolution

This cluster is now intentionally split into small files so protocol expansion
does not force one giant registry table.

### Export And Replay

- `src/export.rs`
- `src/ledger.rs`

Responsibilities:

- durable snapshots
- replay inputs
- audit-friendly runtime bundle structure

These files should stay deterministic and machine-legible.

For a concrete example, follow a DHCPv6 Renew through three boundaries:

| Owner | Input and output | What stays outside |
| --- | --- | --- |
| [Linux UDP collector](../src/live_capture/linux.rs) | Emits packet facts with delivery direction, cookie and a capture-local client endpoint tag where available. | Does not decide which Renew a Reply satisfies. |
| [Protocol inference](../src/export/protocol_ir.rs) | Uses the retained facts to annotate program stages **before** qualifying operations. [Renew attribution](../src/export/protocol_ir/dhcpv6/renew.rs) checks overlapping sends across cookies; the [exchange matcher](../src/export/protocol_ir/dhcpv6.rs) checks phases and XID on one transport. | Neither phase reads a lease database or decides that a lease was extended. An operation label is not a transaction counter. |
| [Linux qualification](live-dhcpv6-qualification.md) | Independently checks the actual client sends/receives, peer state and formal CLI exports. | Gates and private peer records belong to the test, not to production inference. |

Runtime callers select a retained window and optionally a protocol catalog
snapshot. They do not call individual protocol matchers. JSON codecs preserve
packet facts and stage annotations; they do not recompute attribution.

## Dependency Rules

The intended direction is:

1. entrypoints depend on policy and substrate
2. policy depends on substrate and exported data types
3. substrate depends on compiler/registry contracts, not on report formatting
4. reporting depends on produced runtime truth, not on hidden execution paths

## Extension Rules

When extending the system:

- add protocol families in `protocol_profiles/` and `protocols/`
- add generic language/compiler behavior in `crates/gewylang-*`, and only
  Gewyvern-specific semantic/materialization behavior in `src/dsl/` and `src/gewyc/`
- add generic runtime semantics in `runtime.rs`, `flow.rs`, `program.rs`, or `reason.rs`;
  keep protocol-specific exchange qualification under `src/export/protocol_ir`
- add operator rendering in `report_runtime.rs`
- add API output shaping in `data_api.rs`

## Architecture Invariants

Keep these invariants true:

- no source file becomes the accidental home for unrelated policy
- protocol addition should not require redesign of runtime core
- IR evolution should remain visible through compiler-facing reports
- machine-facing export should stay replay-oriented
- collaboration hooks should remain append-only around core truth

## Review Checklist

When reviewing a change, ask:

1. Did it land in the right cluster?
2. Did it preserve dependency direction?
3. Did it document any new cross-layer contract?
4. Did it increase hidden coupling?
5. Did it make protocol or IR evolution easier rather than harder?

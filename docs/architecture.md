# Runtime Architecture

Use this page when you need the runtime-pipeline deep dive.

This page is intentionally a durable internals note. It focuses on:

- the runtime pipeline
- the core IR-bearing concepts
- how plans, sessions, flows, and replay fit together

This page is not the best first stop for:

- the top-level system map
- first-run operator validation
- exact CLI/API contract lookup

For those, start with:

- [docs/architecture-blueprint.md](architecture-blueprint.md)
- [docs/system.md](system.md)
- [docs/book/how-to-validate-runtime-surface.md](book/how-to-validate-runtime-surface.md)
- [docs/surface-stability.md](surface-stability.md)

## Role In The Shelf

Treat this page as the runtime-pipeline deep dive, not the architecture front
door.

Use it when you already know the broad system shape and now want:

- the explicit runtime pipeline
- the meaning of plans, sessions, flows, reasons, export, and replay
- the current kernel-facing/runtime-facing boundaries in one place

If you still need the project map first, step back to:

- [docs/system.md](system.md)
- [docs/architecture-blueprint.md](architecture-blueprint.md)

## Companion Shelves

Read this page alongside:

- [docs/system.md](system.md)
  for the higher-level layered map
- [docs/architecture-blueprint.md](architecture-blueprint.md)
  for the quick design sheet
- [docs/architecture-blueprint-modules.md](architecture-blueprint-modules.md)
  for the source-cluster dependency view
- [docs/module-boundaries.md](module-boundaries.md)
  for file ownership and layering rules
- [docs/service-behavior.md](service-behavior.md)
  for long-lived runtime/API posture instead of pipeline internals

## Pipeline

The current pipeline in code is:

```text
Template
  -> Fragment Registry
  -> Attach Planner
  -> Loader / Probe Path
  -> Fact Stream
  -> Transport Flows
  -> Program Flows
  -> Reason Chains
  -> Export JSON
  -> Deterministic Replay
```

## Core Concepts

### Fragment

A fragment is the smallest attachable capability unit. It includes:

- a unique fragment id
- a version
- hookpoint declarations
- emitted fact kinds
- required fact kinds
- map specifications
- capability flags

The runtime treats fragment metadata as the embryo of IR. A fragment does not
know about windowing, program reasoning, or final protocol interpretation.

### Fragment Registry

The registry owns all available fragment descriptors. It is responsible for:

- ensuring fragment ids are unique
- resolving descriptors by id
- building `AttachPlan`
- rejecting hookpoint conflicts
- rejecting fact ownership conflicts
- verifying required fact coverage

### Attach Plan

An attach plan is the read-only runtime IR for a session. It contains:

- fragment inventory
- hook graph
- fact graph
- dependency graph
- coverage report

The plan does not compile eBPF. It manages composition order, ownership, and
runtime consistency.

### Loader

The loader layer turns an attach plan into real or synthetic attach outcomes.

Current implementations include:

- `NoopLoader`
- `StaticFailureLoader`
- `LinuxProbeLoader`

The Linux probe path already supports real smoke/probe execution for:

- `tracepoint`
- `kprobe`
- `tc ingress`

Attach results are materialized into `AttachReport` and then influence runtime
behavior directly, including fact-ingest gating.

### Template

A template is the session recipe:

```text
Template = Fragment Set + Window Profile + Reason Profile + Program Model
```

Each part has a separate job:

- fragment set controls available evidence
- window profile controls session materialization bounds
- reason profile controls deterministic reduction into reason chains
- program model controls how transport evidence becomes program-flow structure

### Template Binding

`TemplateBinding` is the current Gewyvern materialization of GewyLang source.
Product-independent parsing, expansion and compiler-stage exchange live in
`crates/gewylang-*`; `src/dsl/` supplies the product semantic host. It is not a
placeholder for a future parser or a container for generated eBPF bytecode.

Its role is to carry:

- a validated template
- fragment-level parameter bindings
- template-local evidence tier overrides

This boundary is intentional: GewyLang lowers into fragment selection,
parameterization and evidence predicates. Existing kernel probes remain separate
build inputs; attach and sampling diagnostics determine what can actually be
observed. A compiled binding is not proof that every required hook or payload
offset is available on a live host.

### Runtime Session

`RuntimeSession` is the session-level orchestrator. It owns:

- selected template
- validated window profile
- selected reason profile
- attach plan and attach report
- ingested facts
- rejected facts
- freeze timestamp

The session is window-bounded and can be exported after freeze.

After `freeze(end)`, the materialized session is bounded to the active window
`[end - duration_ms, end]` plus the allowed late-arrival tail `lateness_ms`.
Facts outside that range are excluded from export, transport flows, program
flows, and reasons.

Facts emitted by fragments that failed to attach are rejected at ingest time and
tracked as audit records.

`RuntimeSession::from_batch` freezes a finite input at its greatest timestamp,
including timestamps from rejected records (Unix epoch for empty input).
Incremental callers still choose the cutoff explicitly. Admission appends facts;
freeze, inspection and export see stable fact-ID order, with equal IDs in arrival
order. Only out-of-order input needs sorting. Immediate rejections retain arrival
order; window exclusions are appended in fact-ID order. Inspecting an incomplete
UDP offload group does not remove it from a still-open session.

### Transport Flows

Transport flows are reconstructed from fact streams. They are the evidence
layer, not the final semantic aggregation. Right now they track:

- lifecycle boundaries
- route/path segments
- process identity when available
- evidence indexes
- confidence score
- `fragment_sources`

When route fingerprint changes, the current implementation rotates into a new
transport flow snapshot for that cookie.

### Program Flows

Program flows sit above transport flows. They are the beginning of the
"network-module decompilation" layer: instead of only saying that packets or
state transitions happened, they try to describe what network function a
program implementation was performing.

Declarative program rules and declarative reason rules now compile into the
same shared IR skeleton:

- flow predicate
- optional signal
- narrative template
- dedupe flag

That lets the DSL stay protocol-agnostic while keeping actual runtime evidence
strictly grounded in the selected fragment templates and their parameters.

The registry now statically validates that a binding's rule skeleton is
supported by the chosen fragment set. In other words, IR declarations are only
accepted when the current fragment inventory can actually emit the evidence
those predicates, signals, and narratives depend on.

Current built-in program-flow operations are intentionally generic:

- `connect_flow`
- `datagram_exchange`
- `unknown`

Templates may also emit custom operation ids through `ProgramModel`, which lets
the runtime start describing network-function intent without waiting for a full
external DSL.

Program flows currently include:

- bound process identity
- operation kind
- referenced transport flows
- ordered stages
- module-level narrative

### Program Model

`ProgramModel` is the current embedded rule layer that materializes
`program_flows`.

Today it is implemented as Rust data attached to templates:

- operation id
- ordered rules
- rule predicates
- optional emitted stage kinds
- optional narrative rendering

This is not the final DSL. It is the first explicit bridge from fragment/fact
evidence toward a protocol-agnostic rule-driven engine.

### Reason Chains

Reason chains are built from physical facts plus runtime structure. The current
implementation provides two built-in L1 views:

- `handshake_l1` for TCP handshake-oriented reasoning
- `udp_datagram_l1` for UDP packet and route reasoning

Both views export:

- TCP state timeline when applicable
- path segment events
- key events
- narrative lines

### Export and Replay

The export bundle contains enough state to recompute L1 offline:

- all facts
- fragment inventory
- attach plan
- attach report
- window profile
- reason profile id
- materialized transport flows
- materialized program flows
- materialized reasons

Generic replay parses export JSON, rebuilds a runtime session, rechecks accepted
facts and recomputes transport flows and reasons. It fails if a recorded accepted
fact would now be rejected. Program flows, protocol IR, timing and findings come
from the recording, not a rerun of a default program. Exact adapter/rule
reanalysis is a separate check. See the [replay contract](export-format.md#replay-contract).

Repeated batch analysis can create a caller-owned `RuntimeExportContext` once
and use `export_bundle_with_context` or `into_export_bundle_with_context`.
The context retains an immutable protocol-catalog summary snapshot, avoiding
filesystem rediscovery for every export. It contains metadata, not captured
facts, and is not a process-global cache. Recreate it explicitly when catalog
updates should become visible. The original export methods retain their existing
rediscovery behavior. A snapshot can also be supplied through
`RuntimeExportContext::from_protocol_catalog` to share an already discovered
`ProtocolCatalogSnapshot` within an operation.

For Linux `--serve` capture, the operation is one run, not one window.
Before attaching, the host binds the registry and export context together.
When a display name is needed it also resolves the target and its protocol
surface once. Running API snapshots share that same immutable catalog;
unknown entries do not fall back to a newer registry. The terminal archive
uses the same summaries. A restart discovers a new catalog. This is separate
from the capture binding and does not pool facts or ledgers between windows.

For continuous Linux UDP capture, the caller alone owns the libbpf reader,
links, offload reservations and active fact buffer. It transfers an owned
window and its cumulative counter snapshot to one scoped publisher. A slot
stays occupied until analysis, output, checkpoint and any API publication
return successfully; receiving the message does **not** free another slot.
There is no queue of additional sealed windows. A slow publisher stretches
the active window without increasing its capacity. The reader checks for
publication errors between consumes, including before the next cut is due.

The initial API view is synchronous. On shutdown the reader detaches and
drains before waiting for the outstanding publication. Only after joining
the publisher may the caller write a stopped or failed terminal view. A
failed write is not a network drop. One-shot capture has no publisher thread.
See [window limits and backpressure](live-udp-capture.md#window-limits).

Live capture hands one bounded window to `RuntimeSession::ingest_batch`.
It uses the same per-fact admission and rejection order as `ingest`, can
reuse the input vector on a fresh ledger, and does not implicitly freeze
the clock. `from_batch` additionally freezes at the latest input timestamp,
including rejected inputs. A full capture window still validates ordinary
datagrams before counting budget drops; offload groups keep their separate
reservation, expiry and whole-group admission rules.

The opt-in Linux continuous-capture validation adapter also reuses payload-index
buffers and their fixed fragment labels after checking the batch and any
sampled replay. This private pool retains at most 256 maps of at most 64
payload-byte entries and 256 fixed-size labels. Every value is overwritten
before reuse, and length/offset mismatches rebuild the index.
Invalid record framing, clocks or CPU identifiers are rejected before taking a
buffer. The pool is dropped with its sink. Public `PacketMetaFact`/export formats
and ordinary runtime callers are unchanged; this is not a global allocator,
an unbounded session cache or cross-batch analysis. Cached payload values remain
in owned memory until overwritten or the sink is dropped; they are not prior
facts available to subsequent analysis.

## Current Limits

- eBPF programs are still hand-written C, not generated from IR
- Gewylang lowers DSL rules into runtime models; this is not whole-pipeline BPF generation
- reason profiles are still intentionally small and conservative
- `tc egress` is not implemented in the real Linux probe path yet
- export JSON is still an internal project format, not a public stable schema

These limits are intentional. The current line still prioritizes debugger structure,
determinism, and a clean path toward protocol-agnostic modeling over breadth.

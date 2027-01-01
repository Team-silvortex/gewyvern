# Leselang Documentation Module

Documents Leserpent's Leselang integration, host contracts and compatibility evidence.
Independent language development belongs in the separate Leselang repository.

Leserpent is a reference host, not the language's required runtime.
The intended core is a hostable Rust crate plus a narrow protocol/FFI surface for other languages. GUI automation is one host profile; a shell for nuis OS
and sirius kernel is a distant host profile, not an implemented capability.
No GUI framework is automatically compatible; each one needs a developer-owned
adapter or generated framework binding against the Leselang UI protocol. The
`UiAdapterManifest` is the shared proof for that binding.

## Start

1. [First GUI automation tutorial](../book/tutorial-leselang-gui-automation.md)
2. [Current language contract](../leselang-language.md)
3. [Renderer-neutral UI IR contract](../leselang-ui.md)
4. [Leserpent 2.0 architecture](../leserpent-2-architecture.md)
5. [Gate-based delivery roadmap](../leserpent-2-roadmap.md)
6. [Computation, pure recovery, bounded loops, atomic chains and named group results](../leselang-control-flow.md)
7. [Independent embedding architecture and extraction gates](../leselang-embedding.md)
8. [Runnable product-free Rust host and bounded two-instance event loop](../../crates/leselang-vm/README.md#runnable-native-host)
9. [Independent repository ownership and product handoff](../leselang-repository-handoff.md)

## Contracts

- [Domain and protocol compatibility](../../crates/leserpent-protocol/COMPATIBILITY.md)
- [Project status tensor](../project-status-system.md)
- [Runtime-core documentation owner and pinned historical provenance](../../crates/leselang-runtime-core/README.md)
- [GewyLang module](gewylang.md)

## Current Boundary

Leselang and GewyLang are separate languages: GewyLang defines protocol behavior;
Leselang controls explicitly adapted hosts, including Leserpent orchestration and UI.

The 2.3.0-and-later phase separates repository bootstrap from full runtime acceptance.
The public MIT-licensed [LeseLang repository](https://github.com/Team-silvortex/leselang) owns the language.
In the current tree, the product now pins its published 0.5.3 Git revision
for all three cores. This pins source, not an upstream release.
Full independent VM acceptance remains open. The native source checkpoint retains
its original metadata and flags; it is not a durable VM or release-publication gate.
See the handoff document for recorded source inventories, compatibility facades and the
single-source ownership rule. The source exporter is retired; use `cargo dev check leselang`.

Local `leselang-hir`/`leselang-vm` retain `leserpent-profile`, unlike independent packages.
Product code/tests use `leserpent-hir`/`leserpent-vm`; `sqlite-journal` selects
the product durable backend. Cargo feature unification is not an authority boundary.
Shared HIR owns compilation, evaluation and reply-gated sessions. Hosts retain
live authority, authentic replies, native work bounds and external cancellation.

The command adapter owns product data, captures and the shared execution environment;
the reference VM retains execution grants, schema/identity gates and journal policy.
Adapter-only tests now execute captured successors through the shared HIR without
VM/SQLite linkage. In-memory wire round-trips do not prove durable recovery.
See [VM profiles and adapter ownership](../../crates/leselang-vm/README.md) and
[the captured-execution proof](../leselang-embedding.md#adapter-only-captured-execution-proof).

Complete two-host coverage, host-neutral durable graph recovery and full reference parity
remain open. Track acceptance in the status tensor; use the linked contracts for details.

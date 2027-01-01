# Architecture Blueprint

This is the canonical system-level architecture for the active `2.10.x` line.
It describes Gewyvern, GewyLang, Leserpent, and Leselang as one system while
preserving their independent product and process boundaries.

Use the deeper pages only after this one:

- [Gewyvern runtime internals](architecture.md)
- [Gewyvern source modules](architecture-blueprint-modules.md)
- [Leserpent 2 architecture](leserpent-2-architecture.md)
- [GewyLang system](gewylang-system.md)
- [Leselang language](leselang-language.md)
- [Leselang independent embedding](leselang-embedding.md)
- [architecture change protocol](architecture-coordination.md)
- [post-2.0 evolution](architecture-evolution.md)

## System Thesis

The project is a **replayable, protocolized network debugging fabric**.

It turns bounded kernel and user-space evidence into deterministic network
program explanations, then exposes the same versioned control semantics to
humans, conventional automation, and models. It is not one large application:
each layer remains independently useful and communicates through explicit
contracts.

The shortest expression of the paradigm is:

```text
declare observation -> collect evidence -> reconstruct behavior
-> decide through durable authority -> perform bounded effects
-> project the same truth to GUI, CLI, and code -> replay
```

This is the project's advantage zone. Protocol coverage, eBPF, orchestration,
and GUI automation matter because they reinforce this loop, not as unrelated
feature counts.

## Four Planes

### Evidence Plane

Owned by Gewyvern and GewyLang.

```text
GewyLang package
  -> compiler and typed binding
  -> prebuilt fragment selection and parameters
  -> attach plan
  -> eBPF and user-space facts
  -> transport flows
  -> program flows
  -> conservative reason chains
  -> replayable reports and machine projections
```

Gewyvern owns observed truth. It remains a standalone Linux-first debugger and
must never require Leserpent, a graphical client, an account, or Etragon in
order to collect, explain, export, or replay evidence.

GewyLang selects and parameterizes known capabilities. It does not generate
arbitrary kernel programs. This keeps verifier risk, privilege, and evidence
shape bounded by reviewed fragment templates.

The [saved-report path](architecture-blueprint-modules.md#saved-evidence)
does not run the collector. At build time the compiler lowers reviewed
[offline transition rules](gewylang-contract.md#offline-event-transitions)
into one native policy library per reader. At read time the product validates
saved inputs and assembles cross-layer observations. Leserpent can separately
[compare two saved UDP windows](leserpent-2-roadmap.md#read-only-evidence-comparison)
without a rule engine. The optional [saved source record](leserpent-2-roadmap.md#saved-source-records)
keeps the API publication generation and run ID on the Gewyvern side;
Leserpent supplies the authority, runtime and expected revision. A changed
generation invalidates one side, never the other. Neither path proves the
identity of a live source.

The [authorized read path](leserpent-2-roadmap.md#authorized-session-reads)
uses the existing daemon session instead of trusting file labels. Only the
daemon contacts its registered target. The CLI and Hub receive the same
bounded observation and evaluate it locally. This read neither enters
the mutation queue nor makes a daemon incarnation into a host identity.

### Authority Plane

Owned by the Rust Leserpent domain, runtime, adapters, and `leserpentd`.

```text
CommandEnvelope / Query
  -> identity, capability, revision, and confirmation checks
  -> durable command plan and journal
  -> bounded adapter effect
  -> receipt and authoritative projection
  -> event stream and deterministic recovery
```

`leserpentd` owns control truth: runtime registration, orchestration,
deployment, effect scheduling, persistence, idempotency, and recovery. A
frontend may request an operation, but it cannot define or bypass its policy.

### Intent Plane

Owned by Leselang and the shared Leserpent command/query domain.

Leselang targets an independent embeddable Rust control language; Leserpent is
a reference host, and GUI is one host profile. This blueprint describes
that product integration, not the limit of the language. Its source model is
synchronous. External work suspends as a typed,
journaled effect and resumes through an explicit continuation instead of
exposing ambient `async` state to the program.

The intent plane accepts three equivalent origins:

- a Leselang program, including a model-proposed program
- the native Leserpent CLI
- a typed action emitted by a graphical frontend

All three lower into the same command/query contract. No origin receives a
private authority path.

### Presentation Plane

Owned by replaceable clients and renderer adapters.

- Avalonia desktop
- native mobile hosts
- the TypeScript Web console
- future renderers implementing the same adapter contract

Rust produces renderer-neutral `UiDocument`, event, patch, and presentation
operations. Frontends own native controls, layout, focus, accessibility,
animation, and secret storage integration. They do not own orchestration,
authorization, revision, or effect semantics.

A GUI framework is compatible only after a developer-owned adapter or a
schema-driven generator implements the declared `UiAdapterManifest`. There is
no magical automatic compatibility claim.

### Advisory Sideplane

Etragon is deliberately outside the four-plane authority chain.

It may consume minimized Gewyvern analysis, rank, or append external-model advice. It
cannot replace evidence, rewrite the base diagnosis, authorize an effect, or
become required for ordinary operation. API/local-model drivers replace the old
in-house deep-learning roadmap. It remains an incubating optional sidecar until
UI/federation integration and reproducible provider evaluation are proven; legacy
online-memory data is preserved, not a model-training requirement.

### Shared Native Foundation

Four narrow crates sit below product semantics rather than forming another
authority plane:

- `silvortex-bounded-io` owns security-sensitive bounded file and transport
  mechanics, plus deadline-bounded process capture, without depending on any
  product crate. Gewyvern's external-engine hook and native validators share its
  cancellation, output-limit and worker-budget boundary.
- `silvortex-identity` owns validated runtime, provisioning, retirement, and
  credential identities plus their stable scalar wire representation.
- `gewyvern-install-contract` owns the strict installation and retirement wire
  exchanged between a Gewyvern binary and Leserpent deployment adapters.
- `gewyvern-capture-contract` owns the portable capture counters and reconciliation
  checks. It neither opens a file nor attaches a collector.

These crates may be reused by several planes, but they cannot decide policy or
own durable truth. Their purpose is to remove duplicated mechanism without
creating a new semantic center.

### Language-Owned Boundaries

Leaf contracts plus independent GewyLang frontend, compiler, and IR crates
establish future repository boundaries without creating a shared business
layer:

- `gewylang-contract` owns GewyLang language identity, compiler-stage versions,
  package filename, and bounded source-graph limits. It has no product
  dependency; `gewyvern::dsl` is a compatibility re-export.
- `leselang-host-contract` owns Leselang's product-independent host ABI values:
  principal, revision, capabilities, runtime selector, and bounded effect-input
  validation. `leserpent-domain` preserves its existing imports as compatibility
  re-exports.
- `gewylang-syntax` owns bounded source loading, package/include graphs, the
  canonical syntax AST and parser, and frontend summaries. Its normal dependency
  closure contains only `gewylang-contract`.
- `gewylang-compiler` owns function expansion, parameter binding, canonical
  assignment lowering, the explicit `SemanticHost` value adapter, and the
  `BindingMaterializer` completion boundary. Its normal dependency closure
  stops at `gewylang-syntax` and `gewylang-contract`.
- `gewylang-ir` owns the stable Binding IR and Analysis IR value projections,
  diagnostics DTOs, deterministic model comparison, history snapshots,
  canonical SHA-256 content fingerprints, structural/cross-stage invariant
  validation, strict bounded standalone JSON exchange, typed field diff and
  compatibility classification, and the
  `CompilerProjectionHost` orchestration boundary. Its only workspace
  dependency is `gewylang-contract`; serialization and SHA-256 remain
  product-independent implementation dependencies.

The `leselang-hir` dependency closure, including `leselang-syntax` and
`leselang-host-contract`, has no Gewyvern/Leserpent product dependencies.
That does not yet make the entire language host-neutral: HIR and host values
still name runtime/UI operations. `leselang-command` remains the explicit
Leserpent binding, while VM/UI/observe product result extraction remains staged
work. The [embedding architecture](leselang-embedding.md) defines an unrelated
host proof and a separately tracked standalone-core target. Likewise,
`gewylang-contract -> gewylang-syntax -> gewylang-compiler`, together with the
parallel `gewylang-contract -> gewylang-ir` contract leaf, is a standalone
language-owned boundary. `gewyvern::dsl` remains its source-compatible facade
and implements both compiler host protocols: semantic values are adapted while
lowering, then the canonical assignment stream is materialized into a runtime
binding. Gewyvern produces independent IR values only through its
`CompilerProjectionHost` implementation, while `gewylang-ir` coordinates the
coherent Binding/Diagnostics/Analysis projection set without erasing registry
failures. Its checked projection path blocks incoherent stage sets, and its
wire decoder independently verifies size, schema/version, fingerprint, and
structural invariants. Its diff boundary refuses malformed or incoherent
snapshots before assigning compatibility. `gewyc` still links Gewyvern for the concrete binding,
registry, and adapter implementations; the compiler protocols and value
contracts themselves no longer live in the runtime.

## End-To-End Topology

```mermaid
flowchart LR
    subgraph B1["Kernel or container boundary A"]
        G1["Gewyvern service"]
    end
    subgraph B2["Kernel or container boundary B"]
        G2["Gewyvern service"]
    end
    subgraph H["Host or administrative domain"]
        D["leserpentd authority"]
    end
    subgraph C["Operator clients"]
        A["Avalonia / mobile"]
        W["Web"]
        L["CLI / Leselang"]
    end
    G1 <-->|"versioned machine contract"| D
    G2 <-->|"versioned machine contract"| D
    A <-->|"commands, queries, events, UI IR"| D
    W <-->|"commands, queries, events, UI IR"| D
    L <-->|"commands, queries, events"| D
```

The default cardinality is intentional:

```text
one kernel/container boundary -> one Gewyvern service
one leserpentd authority      -> many Gewyvern services
one Leserpent client          -> many independent leserpentd authorities
```

This keeps capture and privilege local to the observed boundary, control
authority local to an administrative domain, and operator presentation free to
span several domains without silently merging their authority.

Reverse deployment follows the same direction:

```text
client bootstrap credential
  -> install and bind leserpentd
  -> connect to that new authority
  -> authority-scoped deployment credential
  -> install, attest, and register Gewyvern
```

Bootstrap credentials do not become permanent runtime authority, and runtime
credentials do not leak into renderer state.

## Two Languages, Two Jobs

| Language | Declares | Lowers Into | Must Not Own |
| --- | --- | --- | --- |
| GewyLang | what evidence and protocol behavior to observe | fragment/template bindings and runtime IR | arbitrary eBPF generation, fleet authority, UI behavior |
| Leselang | what control operation or UI presentation to perform | typed command plans, UI IR, and effect continuations | packet interpretation, ambient host access, general application runtime |

They meet through versioned machine contracts, not shared hidden state.
GewyLang makes network behavior programmable; Leselang makes operation and
presentation programmable.

## Authority Ledger

Every important truth has exactly one owner:

| Truth | Owner | Read By |
| --- | --- | --- |
| observed facts and reconstructed network behavior | Gewyvern | reports, Leserpent, Etragon |
| protocol package meaning and fragment requirements | GewyLang compiler and registry | Gewyvern |
| commands, revisions, effects, receipts, and durable fleet state | Leserpent Rust authority | every frontend |
| automation execution and continuation state | Leselang VM plus Leserpent journal | CLI and GUI projections |
| native layout, focus, animation, and platform secret handles | each renderer | that renderer only |
| advisory ranking or learned suggestions | Etragon | operators and policy as untrusted advice |

If two modules can both mutate the same truth independently, the architecture
is wrong. Compatibility bridges may translate, but they may not establish a
second authority.

## Atomic Replaceability

GUI, CLI, and Leselang are equivalent at the semantic boundary, not visually
identical.

For the same principal, capabilities, expected revision, and input state:

- equivalent operations lower to equivalent command plans
- authorization and confirmation decisions are identical
- external effects are journaled and recovered identically
- queries and events expose the same domain truth
- only presentation-local behavior may differ

This makes model-driven automation inspectable. A model proposes bounded
Leselang or typed intent; it does not click through an invisible privileged
back door.

## Stable Boundary Contracts

The current architecture depends on these contracts staying explicit:

1. GewyLang source -> expanded syntax, binding IR, analysis IR, and
   `TemplateBinding`.
2. Fragment registry -> attach plan and declared fact capability.
3. Gewyvern facts -> flows, reasons, reports, API projections, and replay.
4. Leserpent domain -> versioned commands, queries, events, revisions, and
   capabilities.
5. Leselang -> typed effects, command plans, UI IR, and continuations.
6. `leserpentd` -> authenticated IPC/HTTPS/WebSocket transport and durable
   authority.
7. Renderer adapter -> complete `UiAdapterManifest` conformance.
8. Etragon -> append-only advisory augmentation.

Transport is not authority. Serialization is not policy. A C#, TypeScript, or
future FFI client may carry a contract without owning its meaning.

## Dependency Direction

The intended source direction is:

```text
renderer hosts
  -> generated/strict client codecs
  -> leserpent-protocol
  -> leserpent-domain

leselang-syntax -> leselang-host-contract -> leselang-hir
                                             |
                                             v
                          Leserpent command/UI adapters -> VM/observe
                                      |
                                      v
leserpent-domain -> runtime -> adapters -> leserpentd
                                      |
                                      v
                           Gewyvern machine contract

silvortex-bounded-io -> Gewyvern / protocol / adapters / CLI / daemon
silvortex-identity -> Gewyvern install contract / leserpent-domain
gewyvern-install-contract -> Gewyvern installer / protocol / adapters
gewyvern-capture-contract -> Gewyvern capture / export / Leserpent saved evidence
gewylang-contract -> gewylang-syntax -> gewylang-compiler -> external tooling
        |                                                  |
        v                                                  v
  gewylang-ir <---------------------------- Gewyvern semantic/analysis host -> gewyc

Reviewed transition source -> gewylang-compiler -> native policy library (build)
Saved report -> Gewyvern reader + native policy -> read-only diagnosis (offline)

GewyLang -> gewylang-compiler -> fragment registry -> Gewyvern runtime -> export/replay
                                                      |
                                                      v
                                         optional Etragon advice
```

The logical Gewyvern runtime remains independent. Generic bounded file,
private atomic replacement, bounded locked append, cross-process lock, HTTP token,
connection-deadline, and absolute-I/O-deadline behavior now lives in the
zero-business-dependency `silvortex-bounded-io` crate. Shared validated
identities live in the zero-product-dependency `silvortex-identity` crate.
Strict Gewyvern installation and retirement messages live in
`gewyvern-install-contract`, which depends only on that neutral identity layer
plus codec and cryptographic primitives. `leserpent-domain` and
`leserpent-protocol` preserve their old public import paths as re-exports of the
same Rust types and modules. The Gewyvern production graph therefore imports no
Leserpent or Leselang product crate while retaining identical identifier wire
bytes.

## The Advantage Zone

The project should compete where all four planes reinforce each other:

1. **Evidence-native debugging**: kernel facts become protocol and program
   explanations rather than an undifferentiated packet stream.
2. **Verifier-safe programmability**: a DSL composes reviewed capture
   capabilities instead of generating arbitrary privileged code.
3. **Replay before automation**: evidence, decisions, effects, and UI intent
   can be inspected and compared after the live incident.
4. **Interface equivalence**: GUI, CLI, and model-driven code share one
   command/query and UI protocol.
5. **Deterministic effect re-entry**: synchronous source semantics survive
   external waits, crashes, retries, and daemon restarts through durable typed
   continuations.
6. **Topology-aware self-hosting**: capture stays near kernels while one client
   can safely coordinate many independent authorities.
7. **Local sovereignty**: the free core remains useful without a hosted
   account, cloud policy engine, or proprietary control service.

Wireshark remains a stronger general packet microscope, proxy tools remain
stronger for interception workflows, and observability platforms remain
stronger for long-horizon telemetry. Gewyvern's distinct category is the
bounded debugging loop that connects protocol-aware evidence, durable control,
and replaceable automation surfaces.

## Scope Guardrails

Do not dilute the advantage zone by turning the project into:

- a general packet analyzer clone
- a transparent interception proxy clone
- a general-purpose eBPF compiler
- a general-purpose programming language or application VM
- a frontend-led control plane
- an ML-led diagnosis authority
- a mandatory cloud service
- a long-horizon metrics warehouse

Integrations with those categories are useful only when they preserve the
authority ledger and feed the debugging loop.

## Current Pressure Map

The status tensor and source map identify four maintenance priorities:

1. Keep the shipped Rust authority and renderer parity proofs green; do not
   confuse a 100% delivery score with permanent maturity.
2. Freeze the ASP.NET/TypeScript implementation as a compatibility bridge and
   add no new semantic authority there.
3. Preserve the completed neutral I/O, identity, install-contract, and
   language-contract extractions; no product semantics or reverse product
   dependencies may leak back into those crates.
4. Finish the language seams: preserve the extracted GewyLang frontend,
   host-generic compiler, and IR projection contracts, then move the concrete
   semantic/registry host into a narrow adapter crate so `gewyc` no longer links
   the full runtime; split Leselang VM/UI product bindings behind the host
   contract without changing wire behavior.
5. Split other internal monoliths along existing contracts when touched. In
   particular, Leserpent runtime/persistence modules should become smaller
   implementation units without changing their public protocol.

Etragon remains explicit deferred work, not a hidden weakness in the core
release.

## Change Routing

- New protocol observation belongs in protocol packages, GewyLang lowering,
  fragment capability, and evidence proof.
- New diagnosis semantics belong in Gewyvern runtime IR and replay tests.
- New fleet operation starts in `leserpent-domain`, then runtime policy,
  adapter effect, transport, Leselang lowering, and frontend projection.
- New GUI behavior starts as renderer-neutral UI IR unless it is strictly
  local layout, focus, accessibility, animation, or secret storage.
- New model behavior must enter through the same Leselang parser, HIR,
  capability, confirmation, and effect limits as human-authored automation.
- New advisory logic belongs in Etragon and stays append-only.

The detailed sequencing rules live in
[Architecture Coordination](architecture-coordination.md). Current maturity,
independence, dependencies, and evidence remain authoritative in the
[project status tensor](project-status-system.md).

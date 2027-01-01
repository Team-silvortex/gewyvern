# gewyvern Roadmap

This roadmap treats `v2.10.x` as the active stable line.
The current shared community release is `v2.10.0`.
This identifies the source workspace, not the availability or validation
of prebuilt packages.

`gewyvern` is no longer on the road to `1.0.0` or `2.0.0`; both seals are now
release history. The current question is how to preserve the released Gewyvern
core and Rust control-plane/automation contracts while community evidence grows.

## Current Line

- last fully documented historical validation baseline: `v0.10.0`
- sealed stable baseline: `v1.0.0`
- current documented checkpoint: the shared community release shown above
- active line: `v2.10.x` maintenance, operator polish, and community validation
- released architecture:
  [docs/leserpent-2-architecture.md](docs/leserpent-2-architecture.md)
- completed delivery record and maintenance roadmap:
  [docs/leserpent-2-roadmap.md](docs/leserpent-2-roadmap.md)

For the durable minor-line record, see
[docs/history/index.md](docs/history/index.md).
For the explicit `0.15.x -> 0.20.x -> 1.0.0` spine, see
[docs/history/v0.15-to-v1-roadmap.md](docs/history/v0.15-to-v1-roadmap.md).
Machine-readable current progress is tracked by the
[project status tensor](docs/project-status-system.md), not duplicated here.

## What `v2.10.x` Means Right Now

At the current checkpoint, the active line should be interpreted as:

- a usable standalone Linux-oriented debugger/runtime with a sealed core
- a stable `gewylang` and `gewyc` surface for real package authoring
- a predictable JSON/HTML/reporting surface for operators and automation
- a project that can collaborate with nearby layers like `etragon` and
  `leserpent` without surrendering its own runtime boundaries
- a system whose protocol shelves, machine contracts, lifecycle evidence, and
  Linux-host validation paths now read as one coherent release posture

It should not be interpreted as:

- a broad observability platform
- a generic control plane
- a promise that every protocol family is fully modeled
- a license to widen core surfaces without discipline
- permission to blur stable core boundaries just because `1.0.0` is shipped

## Current Priorities

### Phase Handoff: Gewyvern And GewyLang To Leserpent

Keep Gewyvern and GewyLang in maintenance for the next work cycle. Fix
incorrect results, evidence loss and regressions first. Defer new protocol
families, syntax and the language-host crate extraction unless a concrete
Leserpent use case needs them. The [protocol map](docs/protocol-capability-map.md)
still sets the limits of live support.

The [reviewed draft workflow](docs/gewylang-llm-guide.md#generate-a-program)
is the authoring checkpoint. The acceptance case is a CoAP draft with
insufficient sampling: reject it, review a proposed repair, regenerate from
the corrected copy, then verify the saved binding and the 30/29 ms timing
boundary in the offline demo. This is not a new release or a Linux capture test.

Leserpent starts with [two saved inputs](docs/leserpent-2-roadmap.md#read-only-evidence-comparison).
Since 2.9.5 the CLI and Hub can [read directly from an authorized daemon](LESERPENT.md#compare-connected-captures)
or [check saved source records](LESERPENT.md#check-saved-source-records).
[Two Linux guests](docs/leserpent-2-roadmap.md#two-guest-recovery-check)
ran separate collectors. CLI and Hub agreed through a publication change,
timeout, disconnect and restart. Those guests shared one physical Ubuntu
machine. The [Ubuntu and Codex Cloud trial](docs/leserpent-2-roadmap.md#ubuntu-and-codex-cloud)
then verified live source identity across separate daemon environments.
The independent-host gate still needs physical-host confirmation: Cloud's
collector ran on a guest kernel, not the managed host kernel.
The [cross-instance timeline](LESERPENT.md#read-the-timeline) separates
recorded spans, estimated clock offsets and observation gaps. The
[clock trial](docs/leserpent-2-roadmap.md#clock-trial) used guest clocks
and synthetic publications. In a separate [live timeline trial](docs/leserpent-2-roadmap.md#live-collector-timeline)
two guest collectors supplied 33 paired CLI and Hub reads. The clients
agreed on recorded and conditional relations, including when not to align.
Since 2.9.6, the [read-only Harness](LESERPENT.md#verify-a-timeline-readback)
lets the Hub and CLI verify one local observation without reading either
daemon again. In the [repeat trial](docs/leserpent-2-roadmap.md#harness-readback-trial),
a verified read of a gap still reported a gap.
The optional [Hub planner](LESERPENT.md#propose-one-timeline-read) now
previews a bounded Lese proposal before a separate approval to read one
row. Its [one live API trial](docs/leserpent-2-roadmap.md#timeline-proposal-trial)
used saved examples, not live collectors. Automated tests stay offline.
Since 2.9.8 the desktop can [continue a review after reopening](LESERPENT.md#continue-after-reopening).
It restores choices, reassesses confirmed rows on fresh inputs and checks
the remainder locally. This does not transfer approval across sessions or
claim unattended execution.

**Since 2.9.9.** [Take over a review](LESERPENT.md#take-over-a-review)
lets a person change conditions while the Hub is reading or checking a
timeline, then hand back just the unfinished work. The desktop rereads
the inputs before it decides what still holds. This is one read-only
review, not a background agent or a new permission to call a model.
An opt-in [desktop Lese session](apps/leserpent-lese/README.md#desktop-actions)
can drive the saved review. It cannot release a human takeover.

### Development Compatibility Boundary

Unreleased builds may retire obsolete operator input when the replacement,
upgrade procedure, and rejection tests land together. The first cut removes
implicit legacy runtime config loading/copying and the old socket-ingest
spellings. Layout v2 also retires automatic protocol, DSL and certificate
imports from the old home directory. See the [operator migration table](docs/runtime-config-contract.md#upgrading-an-older-install)
and [asset upgrade guide](docs/book/reference-runtime-layout.md#upgrade-guidance-from-older-local-installs).
This does not change published releases, saved evidence formats, or Leserpent
client/daemon protocols; those have independent consumers and upgrade paths.

### Toward 3.0: One Incident Across Independent Runtimes

The proposed 3.0 acceptance case is one operator debugging one incident
across two Linux workloads. Success is a diagnosis another operator can
reproduce from the exports, including what was *not* observed. It is not
a target number of protocol packages or an assumption of full packet capture.

| Gate | Demonstration required |
| --- | --- |
| Trust the local evidence | The [equal-timestamp regression](docs/field-findings.md#two-writers-one-history-timestamp), [backfill recovery after two crashes](docs/field-findings.md#a-second-crash-during-late-terminal-recovery) and [expired-only terminals](docs/field-findings.md#only-expired-terminals-arrive-after-recovery) cover distinct cases. [Two interruptions during expired-writer cleanup](docs/field-findings.md#expired-writer-interrupted-during-cleanup) now pass at the publisher boundary. Repeat with a production collector. |
| Compare two independent sources | Keep private state/output per collector. Inspect both run identities, scopes, time windows and loss counters. Ubuntu and Cloud preserved the other side during an outage. Repeat on independently confirmed physical hosts. |
| Reproduce a conclusion | The [read-only CLI](docs/cli-recipes.md#read-saved-reports) has [14 readers with synthetic examples](docs/project-status-system.md#december-27-calibration). Reader availability is not live capture coverage. Memcached request attribution and MQTT handshake correlation require ordered traces, not one-sided captures. Next compare the same incident with the GUI and independent workload logs. Recover the same diagnosis or explicit uncertainty without a live model or privileged remote action. |

These are acceptance targets, not claims about the current release. Keep shared
reads distinct from shared write authority. The [status tensor](docs/project-status-system.md)
remains authoritative for verified progress.

**Delivery through a host.** Judge the result at the point where another
product uses it. The [bounded publication work](docs/project-status-system.md#december-29-calibration)
separates collecting, publishing and accounting under pressure. Its
[terminal examples](project/status/evidence/gewyvern_publication_20261229.json)
also let an offline reader distinguish missing event times, loss and
failed publication. A green readback cannot erase those distinctions.
The [desktop handoff](docs/architecture-evolution.md#delivery-through-another-product)
now lets an operator change one selection, consult the previous summary,
and either verify the full display or [continue just the pending checks](LESERPENT.md#continue-after-an-edit).
The planner receives a new scoped card, not the previous approval. Next
check whether a first-time user can distinguish a verified read from a
successful capture in the installed client. This is not a new permission,
unattended resumption or a replacement for the two-host gate.

### Optional External Analysis

Etragon uses existing models through API/local-service drivers rather than an
in-house model or training stack. Its native provider entry, evidence allowlist,
response validation and advisory-only provenance now include single-source and
target-index read-only residents with per-target pre-inference caching and bounded
round-robin budgets, plus bounded one-shot URL/target batches with explicit partial
coverage and nonzero partial exit status. UI/federation integration,
provider persistence and real-provider evaluation remain open; legacy memory
data stays compatible. See [provider setup](apps/etragon/docs/external-providers.md).
Etragon must never become a prerequisite for Gewyvern diagnosis or Leserpent control.

### 1. `v2.10.x`: Release Maintenance And Operating Confidence

- keep release-gate, remote-Linux, and target-lab validation paths easy to rerun
- keep startup, stop, logs, persistence, and cleanup predictable under failed
  and pathological inputs
- continue simplifying docs, CLI wording, and operator entrypoints without
  reopening machine-contract drift
- improve performance and UX where the stable core is already proven
- keep adjacent apps aligned to the same mainline version and stable boundaries
- distinguish the [tested process-crash cases](docs/production-udp-offload-service.md#changing-retention-between-evictions)
  from the open gates: full collector interruption during expired-writer cleanup,
  power-loss durability, and independent Linux hosts/kernels

The final ten-slot `v1.20.0` through `v1.20.9` closure window completed before
`v2.0.0`. Its proof shelves remain mandatory; expanded platform/device testing
and production signing/notarization continue as post-2.0 work. The completed,
machine-validated sequence remains recorded in
[docs/leserpent-2-roadmap.md](docs/leserpent-2-roadmap.md) and
[project/release/leserpent-2-patch-seal.json](project/release/leserpent-2-patch-seal.json).

Execution shelf:

- [docs/history/v1.0.0.md](docs/history/v1.0.0.md)
- [docs/history/v1.0.0-release-notes.md](docs/history/v1.0.0-release-notes.md)
- [docs/history/v2.0.0-release-notes.md](docs/history/v2.0.0-release-notes.md)

### 2. Post-`1.0.0`: Deliberate Extension Only

- any new protocol or runtime widening should arrive with clear validation
- Linux-first debugger value should remain the center of gravity
- machine-facing changes should be treated as explicit contract management
- nearby tooling may evolve faster, but core surfaces should stay narrow

### 3. `v2.0`: Shipped Rust Leserpent And Leselang Baseline

- preserve Gewyvern as the Linux-first debugger/runtime rather than absorbing
  it into a control-plane rewrite
- keep Leserpent command, query, policy, journal, effect, and replay semantics
  authoritative in Rust
- keep Leselang a synchronous functional language driven by typed,
  journaled effect suspension and re-entry
- preserve Rust CLI, Avalonia GUI, web clients, and model-generated Leselang as
  atomically replaceable through one command/query protocol
- retain the 1.x ASP.NET and TypeScript implementation as a tested migration
  bridge; prohibit a big-bang rewrite

The exact contracts and ordered gates are maintained in:

- [docs/leserpent-2-architecture.md](docs/leserpent-2-architecture.md)
- [docs/leserpent-2-roadmap.md](docs/leserpent-2-roadmap.md)

## Recently Closed Or Historical Lines

### `v0.20.x`: Final Pre-`1.0` Seal

- froze the core release story
- established repeatable release-gate entrypoints
- closed the last broad convergence loop before stable release

### `v0.19.x`: Integrated Debugger And Freeze Preparation

- aligned runtime, docs, and debugger behavior into one integrated story
- hardened reliability, cross-validation, and lifecycle evidence
- reduced accidental surface drift before the sealing line

### `v0.18.x`: Protocol Breadth And Runtime Confidence

- broadened the packaged protocol catalog into a standard-library-like shelf
- validated package-style and physical-host runtime behavior
- hardened pathological container and ingest-failure paths
- handed off to `v0.19.x` with protocol breadth ready to feed integrated
  debugger behavior

### `v0.15.x`: Operationalization

- runtime layout, config, state, and upgrade handling
- logging and operator-triage discipline
- packaged/container/runtime validation as routine practice

### `v0.16.x`: Contract Tightening

- stable event naming and logging discipline
- narrower machine/API/report contract wording
- config schema/version migration rules
- clearer stable-versus-evolving boundaries

Execution shelf:

- [docs/history/v0.16.x-checklist.md](docs/history/v0.16.x-checklist.md)

## Historical Milestones

Earlier lines still matter as reference points:

- `v0.6.x`
  stabilized package and language composition rules
- `v0.7.x`
  improved module-level diagnosis quality
- `v0.8.x`
  hardened operations and performance
- `v0.9.x`
  narrowed the surfaces operators depend on
- `v0.10.0`
  established the last fully documented early validation baseline

Those lines are part of the project's history, but they are no longer the
current release story.

From `v0.13.x` onward, that history is now tracked through explicit minor-line
snapshot pages rather than only through scattered posture notes. Start with:

- [docs/history/index.md](docs/history/index.md)
- [docs/history/v0.13.x.md](docs/history/v0.13.x.md)
- [docs/history/v0.14.x.md](docs/history/v0.14.x.md)
- [docs/history/v0.15.x.md](docs/history/v0.15.x.md)

## Exit Criteria For The `1.0.x` Era

The current stable era should keep converging toward:

- clearer protocol/module conclusions
- safer and more explicit extensibility boundaries
- stronger packaging and container confidence
- better compiler/package authoring ergonomics
- cleaner documentation entry points and reference surfaces
- a stable core that survives ordinary growth without losing discipline

If a proposed change does not improve one of those areas, it should face a
higher bar before entering the stable line.

## Guiding Principle

The path forward should bias toward:

- better diagnosis
- clearer contracts
- steadier runtime behavior
- stronger integration evidence
- less accidental surface area

and not toward novelty for its own sake.

# Project Status Tensor

This page defines the machine-readable project management protocol used by the
released `2.10.x` line and its later evolution.

The source of truth is [project/status/catalog.json](../project/status/catalog.json).
Its protocol schema is
[project/status/schema.json](../project/status/schema.json). Markdown roadmaps
explain intent; they do not maintain a second status table.

The [LeseLang 0.5.3 source check](../project/status/evidence/leserpent_leselang_053_20270101.json)
and [protocol review baseline](../project/status/evidence/leserpent_protocol_review_20270101.json)
record local work between 2.10.0 and 2.10.1. The base build used 0.5.2. Neither record
changes an installed version, the language extraction gates or a maturity score.

## Model

The catalog is a sparse three-dimensional tensor:

```text
architecture x module x feature -> status cell
```

- **Architecture** identifies a product or durable system boundary, such as
  Gewyvern Core, GewyLang, Leselang, Shared Native Foundation, Leserpent 1.x,
  Leserpent 2.0, or Etragon.
- **Module** identifies the implementation and ownership boundary.
- **Feature** identifies the independently judged capability.

Only meaningful intersections become cells. Empty combinations are not
implicitly planned work.

Schema v4 retains the `coverage_requirements` manifest and dated `calibration`
record, and adds pinned external source inventories for evidence. Older catalog
versions must be migrated explicitly, not interpreted as v4. Coverage maps authoritative architecture ownership boundaries, roadmap
gates, and continuous proof shelves onto concrete cells. The manifest covers
Gewyvern Core, GewyLang, Leselang, the shared native foundation, the Leserpent 1.x
bridge, Leserpent 2, the Etragon sidecar, and status governance itself.
Validation is exhaustive and
bidirectional: every architecture with a cell must declare a requirement, every
requirement must reference an existing same-architecture cell, and every cell
must be covered by at least one requirement. This distinguishes a structurally
valid sparse tensor from a complete architecture map and prevents new
architectures from bypassing progress governance.

The canonical cell ID is:

```text
<architecture>/<module>/<feature>
```

## Cell Protocol

Every cell carries:

- lifecycle: current, bridge, target, or retired
- roadmap priority: critical, active, maintenance, or deferred
- maturity: planned, incubating, developing, stabilizing, mature, deprecated,
  or blocked
- completion from 0 to 100
- confidence: low, medium, or high
- independence: internal, reusable library, standalone tool, standalone
  service, or replaceable frontend
- a versioned contract with stability and named surfaces
- dependencies and blockers
- known consumers
- present or planned evidence
- one concrete next gate

Lifecycle describes architectural posture, not maturity or release priority:

- `current`: shipped or otherwise authoritative in the current architecture
- `bridge`: retained compatibility or migration surface with no new authority
- `target`: not yet shipped into the current architecture
- `retired`: historical and no longer part of the supported system

A mature, fully tested component must not remain `target` after its release.
Conversely, compatibility code remains `bridge` even when it is production
quality. This keeps the tensor honest about authority as well as completeness.

Every coverage requirement carries:

- a stable requirement ID and owning architecture
- a kind: ownership boundary, roadmap gate, or proof shelf
- an authoritative repository document
- one or more cells that provide its progress and evidence

Completion is an evidence-backed estimate, not a release promise. Confidence
shows how much trust to place in that estimate. Maturity is categorical and is
never inferred from completion alone. Priority describes current roadmap
attention, not architectural value; a deferred cell remains covered and scored
in the portfolio view.

## Derived Strength

The Rust status engine computes each cell's strength from:

```text
55% maturity + 45% completion - confidence penalty - blocker penalty
```

The score ranks attention; it does not replace the underlying fields. Schema v4
then derives two project views:

- **Delivery:** priority-weighted strength and completion, using critical = 4,
  active = 2, maintenance = 1, and deferred = 0. The JSON field
  `overall_score` is the delivery strength for backward compatibility.
- **Portfolio:** equal-weight strength and completion across every cell,
  including deferred work, exposed as `portfolio_score` and
  `portfolio_completion`.

The default `weakest`, `developing`, and `standalone` attention views exclude
deferred cells. The `deferred` view keeps them explicit instead of hiding them
or letting them distort active delivery.

Calibration also enforces coarse maturity/completion coherence: planned cells
cannot exceed 25, incubating cells cannot exceed 75, and stabilizing cells must
be at least 70. These are consistency fences, not automatic maturity inference.

A `mature` cell is rejected unless:

- completion is at least 85
- its contract is stable
- it has no blockers
- present test evidence exists

Without an `inventory` field, present evidence paths must exist in the repository.
Planned local evidence may point to the intended future location. Existing local
evidence still serializes as `kind`, `path`, and `state`, with no added null field.

### External Source Evidence

An optional `inventory` names a local, protocolized source inventory. In that case
`path` belongs to the inventory's upstream repository, not this checkout:

```json
{
  "kind": "source",
  "path": "crates/leselang-hir-core/src/lib.rs",
  "state": "present",
  "inventory": "project/status/leselang-source-inventory.json"
}
```

[Source inventory v1](../project/status/source-inventory.schema.json) records a
credential-free HTTPS repository URL, a full lowercase Git revision, and sorted,
unique file paths with exact byte lengths and SHA-256 digests. The Leselang
[inventory](../project/status/leselang-source-inventory.json) covers 185 pinned
core source/test files. It replaces local source-path existence as evidence for
303 existing file references without changing their paths or kinds. One old
syntax-directory reference now names its exact upstream `src/lib.rs` entry, for
304 total inventory references. Cell maturity scores are unchanged.

Status validation checks the bounded local inventory and exact entry. It never
runs Cargo, fetches upstream source or requires a sibling checkout. `present`
here means the source identity is recorded, **not** that an upstream file was just
downloaded or a test passed. `tests/leselang_repository_tdd.rs` separately compares
every recorded path, length and digest against the actual Cargo-resolved pin;
upstream execution and product compatibility remain their existing CI gates.

Inventory evidence must be present, not planned. Invalid/missing inventories,
absent entries, malformed or symbolic revisions, duplicate paths, unsafe paths,
unknown fields and symlink inventory paths reject; an existing local source file
is never a fallback. Catalog validation caches each inventory once and allows at
most 32 distinct inventories. Each is limited to 1 MiB, 4,096 files and 4 MiB per
recorded file. Repository-relative paths use canonical `/` components, no parent
traversal, backslashes, drive prefixes or control characters, and at most 1,024
UTF-8 bytes. Components cannot end in dots or spaces, avoiding platform-dependent
path aliases. Recorded source hashes are reviewed data, not auto-refreshed results.

This management-schema change does not change the product version, runtime wire
formats, maturity calibration or the ownership of legacy compatibility suites.

## Independence

Independence answers whether a part can be used outside its current assembly:

- `internal`: meaningful only inside its owning architecture
- `reusable-library`: consumable through a library/data contract
- `standalone-tool`: independently invokable command
- `standalone-service`: independently deployable service
- `replaceable-frontend`: interchangeable renderer or client

The `standalone` query reports non-deferred, non-internal cells only after they
reach at least stabilizing maturity. A planned or deferred standalone component
remains visible in the catalog but is not reported as currently usable.

For Leselang, the [pinned native repository handoff](leselang-repository-handoff.md)
and full runtime embedding are separate cells. The former covers independent
source ownership and Git dependency consumption, not registry publication.
`leselang/language-vm/host-neutral-embedding` is a **developing** target:
individual headless examples and pinned consumer tests exist, but complete
declared-language and host-neutral durable recovery acceptance do not. Mature
Leserpent VM integration cannot substitute for the [embedding contract](leselang-embedding.md).
The distant nuis OS / sirius kernel shell remains a deferred direction.

## December 30 Calibration

The 2.10.1 catalog carries forward the December 30 calibration: 51 cells and 49
coverage requirements. Delivery strength / completion are **93 / 95%**;
portfolio strength / completion are **90 / 93%**. No scoring or priority
changes. Two active cells now have evidence for the last quarter of their
defined scope. Both are **current, stabilizing, 100%, high confidence**.
The installed artifacts below were built from 2.9.7. The calibration
does not establish lossless capture or certify a new package.

- `gewyvern-core/linux-ebpf/bounded-udp-publication`: on a different
  physical host from the arm64 trials, the unmodified 2.9.7 CI DEB and RPM
  ran under the native package managers in separate x86-64 KVM guests.
  Both used the same Ubuntu kernel and memory-backed storage. The
  [installed checks](performance-baselines.md#installed-udp-replay) distinguish
  ring and user-space loss. Stop while blocked detached the hooks, but the
  competing process still got `capture_scope_busy`. Failed publication
  exited 1. Repairing the path started a new run with 64 retained and no
  loss. This adds no protocol families or persistent-storage guarantee.
- `leserpent-2/saved-evidence/capture-comparison`: a separate Mac read
  those statuses through an installed CLI and NativeAOT app. Both came
  from the exact 2.9.7 source revision; the new drivers are local. The
  [receipts](../project/status/evidence/gewyvern_publication_installed_20261230.json)
  identify the two private installs, one deliberately without the optional
  evaluator. Each layout used both the managed link and the resolved app,
  once per raw package input. All eight invocations agreed. The temporary
  link produced a macOS sandbox extension warning per window; the resolved
  executable did not. No Finder, first-use or Apple distribution claim.

The [window check](development.md#replay-publication-changes-in-one-hub-window)
used 30 terminal inputs per installed invocation: six prior examples,
16 new aliases and eight original statuses from one of those packages.
The last eight are **repeat reads**, not additional producer runs.
Seven windows kept related cases together within the shipped command
limit. Each window also read an initial pair, a missing side and the
restored pair: 51 plain comparisons and 30 review attempts per invocation.
In the negative layout explicit review returned `unavailable` (CLI exit 2)
without changing the plain comparison. Even with a verified review, a
clean status alone did not establish a time span (CLI exit 3).

**Separate working-tree check, not a new release.** The [Hub handoff record](../project/status/evidence/leserpent_hub_handoff_20261230.json)
compares two private macOS arm64 NativeAOT builds with the same version
and Rust helpers. On a single installer link, LaunchServices opened the
baseline, changed build, baseline and changed build in order. Each pair's
output matched byte for byte. The new comparison and history markers
appeared only on the changed build. Direct execution through a path alias
still produced a warning; both resolved paths and the LaunchServices
controls were quiet. This narrows the observation, not the cause.

The new [combined button](development.md#leserpent-session-comparison)
was also exercised with and without the optional evaluator. Each layout
replayed **22** existing inputs across five windows without a raw package
override: 37 ordinary comparisons and 22 combined attempts. These are
not additional producer runs or the earlier 30-input installation test.
The change adds no tensor cell or grade. Finder clicks, OS file selection
and first-time comprehension are still unverified.

**Continuing after an edit, same day, different build.** The
[continuation record](../project/status/evidence/leserpent_timeline_continuation_20261230.json)
compares three CLI cutoffs with an in-window review. Moving the cutoff
by 1 ms kept the 19 ms interval, changed the assessment and rule, and
required checking only A's gap. After interruption on the second of two
gaps, continuing checked only B. Clearing history originally hid the
unfinished checklist. The regression now also checks that an independent
visit can finish while an obsolete offer cannot survive.

The private arm64 NativeAOT app returned identical output through its
installer link and resolved path. Five targeted checks ran with this
build. Separate local daemons changed only B's publication generation,
then changed it back. Both changes required checking the interval again,
without another source request for that check. These are working-tree
observations, not a new release, a live provider trial or durable recovery.

**Reopening, separate working-tree build.** The [restart record](../project/status/evidence/leserpent_timeline_restart_20261230.json)
covers opt-in local progress. The process was killed after confirming A
while B's reply was held. On a fresh read the interval and A still
applied, so only B needed a check. Separate local daemon fixtures
changed the instance order, substituted a same-name peer and changed
a publication generation. The clock remained a new observation on every
read. None of this promotes a live-host, identity or release gate.

**Interruption, local builds before 2.9.9.** The [takeover record](../project/status/evidence/leserpent_timeline_takeover_20261230.json)
links the same comparison, read-only rules and source-bound cells. It
distinguishes the operator taking control from the old read actually
finishing. Late results did not earn credit. A fresh read on hand-back
kept supported checks only; the local clock fixture made no new source
requests during takeover and one new pair read on hand-back. No score,
physical-host claim or release status changed. The first run used LeseLang
0.5.1. The [0.5.2 candidate rerun](../project/status/evidence/leserpent_leselang_052_20261230.json)
records the replacement build separately. Its 16 native cases repeat a
subset of the managed cases, not 16 additional scenarios.

**Desktop ergonomics, local builds.** The [local window checks](../project/status/evidence/leserpent_desktop_ergonomics_20261230.json)
cover Hub actions, comparison inputs and the read-only rule editor in
eight built-in languages at four text sizes. The 30-preference reading
check ran separately, without native windows. Keyboard events were
synthetic. This does not certify a packaged app or a screen reader.

**Explaining a review, local builds.** The [local comparison checks](../project/status/evidence/leserpent_review_reasons_20261230.json)
distinguish the reasons at reread from the remaining work after a receipt.
They cover the cutoff, reselection, missing history and returning to an
invalid field. They do not measure first-time comprehension or change a score.

The [source-bound comparison gate](#working-tree-source-records) remains
**target, developing, 75%**. Passing saved files between machines cannot
establish simultaneous live identity, clock alignment or causality.

## December 29 Calibration

The working tree adds one active proof shelf,
`gewyvern-core/linux-ebpf/bounded-udp-publication`, under the existing
Linux module. Its lifecycle is **target**, not a claim about the installed
2.9.6 release. No earlier grade, priority, scoring rule or GUI inventory
changed. Do not count this shelf as another live protocol, a second
physical host or an additional vote for archive recovery.

The updated local catalog has **8 architectures, 29 modules, 51 cells
and 49 coverage requirements** (33 ownership, 7 roadmap, 9 proof).
Weighted delivery strength / completion are 93 / 95%; the equally
weighted portfolio including two deferred cells is 89 / 92%. The
[previous checkpoint](#december-27-calibration) and released 2.9.6
inventory remain historical. The new cell is `developing`, 75%, medium
confidence. The first three checks have local evidence; the last is open.

Each gate is worth one quarter of this cell:

1. **Single outstanding window.** The [publisher tests](../src/main/capture_runtime/pipeline.rs)
   distinguish receiving work from acknowledging it. The open window keeps
   its own limit. A worker failure is not a successful publication.
2. **Recovery under a blocked publisher.** The [Linux cases](live-udp-capture.md#publisher-backpressure)
   separate resume, stop while blocked and output failure. The
   [redacted terminal statuses](../project/status/evidence/gewyvern_publication_20261229.json)
   retain the actual counts and state, not a live binding. In particular
   4,096 retained plus 3,904 discarded accounts for 8,000 observations;
   neither reconciliation nor a successful read means lossless collection.
   Separate nonempty-window trials (four, four and two vCPUs) add a
   64-observation first window. They distinguish 4,096 IDs in the final
   export from 4,160 retained across the run. Only the read-before-stop
   case checked both files; the pending-stop case sampled the last one.
3. **Sustained comparison.** The [paired working builds](performance-baselines.md#bounded-udp-publication)
   used unchanged window and fact limits. Both completed repeated recovery
   and an hour under load in each of the two- and four-vCPU profiles.
   Less ring loss did not consistently mean a higher retained fraction.
   Earlier four-vCPU timeouts and instrumented timings are separate.
   The [offline checks](../tests/native_validation_harness_tdd/capture_pressure_pipeline.rs)
   reconcile the record, not a speed target.
4. **Independent installed replay.** Repeat the pressure and recovery check
   on another host with an identified installed build. Compare the consumer's
   result with the producer's status, including a changed run and a failure.

The [saved-reader regression](../crates/leserpent-cli/tests/saved_evidence/publication.rs)
uses the same path for several runs. Replacing its contents must replace
the reported run and gap. A terminal status without events cannot supply
a timeline, even when the optional reader verifies the displayed result.
In the [recorded replay](../project/status/evidence/gewyvern_publication_20261229.json),
the [macOS window](development.md#replay-publication-changes-in-one-hub-window)
and CLI agreed on 15 comparisons: two reads of each of six statuses
(plain and verified), the initial pair, a missing file and the restored
pair. The clean restart's status yielded `unknown_span` (`status_only`).
Removing B instead yielded `gaps` (`missing`, `no_capture`). Both returned
exit 3 for different reasons. Restoring the original timestamped example
restored its 19 ms overlap and exit 0. In a separate unbundled trial without
the evaluator, all nine plain comparisons agreed and all nine explicit CLI
verification requests returned exit 2 without losing the report. The
follow-up window test used private helper copies. Two normal reads, two
failed review attempts and one successful review after restoring the
evaluator all preserved the comparison. The second absence did not leave
a visible or accessible success message. The desktop build was .NET
Release, not NativeAOT. This does not certify a
live session, the installed GUI, another host or first-use clarity.

In three more launches, the [reselection check](development.md#leserpent-session-comparison)
held two already valid readbacks per window. The old result was rejected
both while B was missing and after reselecting the same B. All six new
reviews succeeded without changing A or the rule. This used an updated
probe build (see `reader_replay.reselection`), not six additional samples
in the earlier 15 comparisons. The probe intervened at the controls and
requested each new review explicitly; it did not test automatic delegation.
See the [handoff criteria](architecture-evolution.md#delivery-through-another-product).

## December 27 Calibration

The [2.9.4 evidence record](../project/status/evidence/gewyvern_saved_evidence_20261227.json)
distinguishes the pushed revision from the earlier migration worktree.
On that revision the full native library suite passed 129 tests on macOS
and Linux. The macOS product CLI returned `observed` (exit 0) for 42 saved
examples and `gaps` (exit 3) for 28. A companion DNS status is not a
standalone observation. The [inventory tests](../tests/project_status_inventory/saved_evidence.rs)
replay each named verdict, not just the totals. The 56 single-package rebuild
checks and CLI byte comparisons were **pre-release experiments**, not a
benchmark of the pushed revision or evidence of live protocol support.

The calibration date marks a review of judgments, not a new run of every
historical test. The original cells keep their grades. New cells separate
claims that can fail independently; adding a reader does not add another
vote to the delivery score. For these cells, each gate below has equal
weight within its cell. The catalog records the next unproven step.

- **Shared snapshot v1:** exact decimal counts, checked reconciliation,
  loss distinct from final accounting, and bounded saved-window admission
  have producer and reader tests. This contract does not open a collector.
- **Offline transition bindings:** declaration checks, typed guards and
  projections, generated indexes and operations, and product-host parity
  are covered. Running emitted bindings in an unrelated consumer is open.
  This is not a change to the stable Binding IR or kernel attach path.
- **Policy hosts:** catalog selection, independent package tests, generated
  policy parity and experimental warm-build isolation are covered. Repeat
  isolation on a clean pinned revision. A product relink is not a host rebuild.
- **Offline diagnosis:** bounded input rejection, explicit gaps, ordered or
  cross-layer correlation and per-sample CLI reproduction are covered. The
  same incident still needs comparison with the GUI and independent logs.
- **Linux observers:** use the [protocol map](protocol-capability-map.md),
  not the offline reader list. Ten TCP commands cover nine families; seven
  UDP families share `--capture-udp-port`. Each route has entry, peer and
  boundary evidence. Independent-host/kernel repetition remains open for
  both. No new live runs or broader capture claims are implied.
- **Saved comparison:** bounded file reads, separate source outcomes and
  local CLI/Hub projections exist. Retain installed parity for loss, a
  replaced run and a missing side. The optional **read-only rules** have
  a pinned process and two Boolean profiles. A separate [timeline Harness](../apps/leserpent-lese/README.md#timeline-harness)
  checks an explicitly approved observation against the current view. The
  source-build checks cover cancelled and stale visits. Offline replay
  exercises 154 client projections: 56 clock ranges and 98 without an
  estimate. The optional [single-row proposal](../LESERPENT.md#propose-one-timeline-read)
  path replays 238 row reads (84 recorded, 56 clocks, 28 A gaps, 70 B
  gaps) from those same projections, not new captures. Its desktop probe
  uses simulated model responses and a real local VM. One separate
  [live API trial](leserpent-2-roadmap.md#timeline-proposal-trial) verified
  a proposed read of saved synthetic spans. No read may upgrade a gap.
  Installed desktop, cold-start vault and provider reliability checks
  remain separate.
- **Source-bound comparison** started as a planned [post-2.0 target](leserpent-2-roadmap.md#read-only-evidence-comparison).
  The seven completed roadmap gates and the frozen 2.0 GUI inventory are
  unchanged; their scores are not coverage of new features.

### Working Tree: Source Records

**Three of four gates** (developing, 75%) have working-tree evidence:
the [saved-record regression](leserpent-2-roadmap.md#saved-source-records)
rejects mixed generations, and the [authorized session reader](leserpent-2-roadmap.md#authorized-session-reads)
obtains both read points around one export and preserves the available
side on disconnect. [Local tests](../crates/leserpent-cli/tests/live_evidence.rs)
exercise real IPC, HTTPS and Avalonia on macOS using synthetic target data.
[Two separately booted KVM guests](leserpent-2-roadmap.md#two-guest-recovery-check)
also exercised real collectors, same-named registrations and recovery.
The [redacted run record](../project/status/evidence/leserpent_capture_pair_20261227.json)
counts one physical Linux host. That December 27 preflight did not run a
collector on Codex Cloud.
The separate [timeline trial](leserpent-2-roadmap.md#clock-trial)
used real guest clocks with synthetic local publications. It exercises
clock uncertainty and missing observations, not production capture in
the guests. The [relative readings](../project/status/evidence/leserpent_timeline_pair_20261227.json)
are replayable offline. The [live timeline trial](leserpent-2-roadmap.md#live-collector-timeline)
used production collectors in both guests. Its [record](../project/status/evidence/leserpent_collector_timeline_20261227.json)
separates 33 comparisons from unmodified 2.9.5 source, 11 with a local
Hub rendering check and [33 with the working-tree Harness](leserpent-2-roadmap.md#harness-readback-trial).
Three ordinary repeat reads after a visit kept no old receipt. They are
not included in the paired count. All used the same physical host.

**December 30, 2.9.7.** [Ubuntu and Codex Cloud](leserpent-2-roadmap.md#ubuntu-and-codex-cloud)
verified live reads across two separate daemon environments. The [record](../project/status/evidence/leserpent_independent_pair_20261230.json)
separates 35 comparable pairs from 18 publication transitions. All 35
agreed on the source projections and raw relations. The two readers used
different clock bounds; [replay](../crates/leserpent-protocol/src/saved_evidence/tests/collector_replay.rs)
preserves one justified difference in their estimates. The separate
[same-name regression](../crates/leserpent-cli/tests/live_evidence/same_name.rs)
uses synthetic collisions, not additional field observations.

The independent-host gate remains open **at its physical-host boundary**.
The collectors ran in KVM and TCG guests; the Cloud physical host was not
attested. This strengthens the first three gates without changing the
75% score, frozen GUI inventory or product version.

## December 13 Evidence Update

The `gewylang/compiler/parser-lowering` cell now tracks the
[capability catalog, draft checks, guarded proposals and source generation](gewyc-json.md#catalog-surface).
The compiler contract inventory revision is independent of the product
version and the JSON schema versions. The [field contract](gewyc-field-contract.md#preflight-surface)
still distinguishes evolving repair fields from stable decisions.

The [Leserpent comparison](leserpent-2-roadmap.md#read-only-evidence-comparison)
now has offline CLI and Hub evidence, not a new live GUI coverage claim. No maturity, scoring
or calibration date changed. Passing the synthetic authoring example does
not qualify additional live capture paths.

## December 7 Calibration

Successful Linux attachment is a prerequisite, not proof that a protocol was
parsed correctly. The original `gewyvern-core/linux-ebpf/scoped-tcp-observers`
review covered the formal CLI evidence for HTTP/1.1 status, HTTP/2, Redis RESP2,
PostgreSQL, binary Memcached, MySQL and MQTT. The
[field qualification guide](field-validation.md) distinguishes real peer
results from controlled framing tests. Neither substitutes for the other.

Completion counts four equally weighted gates for this cell: shipped CLI
entry points for all seven, comparison with independent real peers on Linux,
controlled boundary cases that distinguish incomplete from trusted results,
and repetition of the seven real-peer checks on a second host with a different
kernel. Evidence closes the first three, not the fourth. Confidence is high
**within the declared scope**: plaintext IPv4 loopback, with direction and
event limits specific to each observer. For example, the [HTTP/2
record](live-http2.md) distinguishes client and server flow-control events;
it does not certify arbitrary TCP reassembly or decryption.

The attach and UDP recovery cells retain their previous judgments. Protocol
fixtures and test-driver rewrites do not advance GUI, language embedding or
packaging maturity. The release checkpoint and scoring weights are unchanged.

## November 27 Calibration

The release checkpoint and scoring model are unchanged. Two capabilities
previously buried in wider cells are now independently judged:

- **Linux UDP publication recovery:** the [field evidence](production-udp-offload-service.md#graceful-shutdown-with-an-occupied-ring)
  covers five process/storage scenarios: graceful drain (6 runs),
  forced stop (6), status-only write failure (8) and both CLI outputs read-only
  (8), and [API state plus both CLI outputs read-only](production-udp-offload-service.md#api-state-and-both-cli-outputs-read-only)
  (4). All use the original sockets and cover IPv4 and IPv6. Graceful drain
  uses a new output directory; the other 26 runs restart on the original paths.
  This closes the defined five-scenario matrix, not the wider durability
  contract. Three subsequent [history writer interruptions](production-udp-offload-service.md#interrupted-history-publication)
  cover a partially written archive. A [retention-limit check](production-udp-offload-service.md#repeated-interruption-at-the-retention-limit)
  separately verifies nine post-rename, pre-index kills across three full shelves.
  The [post-index prune check](production-udp-offload-service.md#interrupted-prune-after-index-replacement)
  separately covers partial eviction and repeated interruption of the same
  cleanup. A [multi-directory shrink and restart](production-udp-offload-service.md#changing-retention-between-evictions)
  verifies that the old plan drains before a higher or lower limit is committed.
  A [two-collector check](field-findings.md#two-collectors-commit-in-reverse-timestamp-order)
  covers reverse-order terminal commits with conflicting limits on one host.
  [Three process kills on each side of the backfill index switch](field-findings.md#interrupted-late-terminal-on-either-side-of-the-index-switch)
  preserve the committed head and readable delta; the next terminal restores
  the physical retention bound. [Six double-crash trials](field-findings.md#a-second-crash-during-late-terminal-recovery)
  also interrupt the recovery writer before old-plan discard or during victim
  deletion. [Expired-only submissions](field-findings.md#only-expired-terminals-arrive-after-recovery)
  now drain both kinds of debt without replacing the published view.
  Power loss and independent kernels remain separate gates. Maturity
  remains stabilizing.
- **Leselang native foundation:** the independent MIT repository, exact Git pin,
  resolved-source checks and retained product compatibility tests close the
  repository handoff. They do not change the separate embedding judgment.

The remaining cells keep their prior judgments. In particular, protocol-package
breadth does not imply general production TCP capture; the five recovery
fixtures are not new GewyLang, Leserpent GUI, shared I/O or release proofs.
Etragon and the desktop account proof remain deferred. For current scores and
rankings use the native summary rather than adding percentages across cells.

## Native Commands

```bash
cargo run --bin gewyvern_status -- validate
cargo run --bin gewyvern_status -- summary
cargo run --bin gewyvern_status -- weakest --limit 10
cargo run --bin gewyvern_status -- mature
cargo run --bin gewyvern_status -- standalone
cargo run --bin gewyvern_status -- developing
cargo run --bin gewyvern_status -- deferred
cargo run --bin gewyvern_status -- gui
cargo run --bin gewyvern_status -- lese
cargo run --bin gewyvern_status -- summary --json
cargo run --bin gewyvern_status -- gui --json
cargo run --bin gewyvern_status -- lese --json
```

Queries can be narrowed:

```bash
cargo run --bin gewyvern_status -- developing \
  --architecture leserpent-2

cargo run --bin gewyvern_status -- weakest \
  --module language-vm --json

cargo run --bin gewyvern_status -- standalone --module saved-evidence --json
cargo run --bin gewyvern_status -- weakest --architecture leserpent-2 --lifecycle target --json

cargo run --bin gewyvern_status -- mature \
  --priority critical --json
```

Use `weakest` for planned work: `developing` excludes planned cells and
`standalone` excludes unproven internal targets. The default attention views
exclude deferred work; use `deferred` to inspect it explicitly.
JSON output is the automation and model-facing surface. Human output is an
operator convenience and is not a stable parsing contract.

## Update Protocol

Any change that adds or materially changes an architecture, module, feature,
priority, contract, dependency, blocker, or extraction boundary must update the
catalog in the same change.

Use this order:

1. add or update dimension entries
2. add or update cells
3. assign roadmap priority from the current scope rather than component prestige
4. record contract version and stability
5. record dependencies, blockers, consumers, and evidence
6. choose the next falsifiable gate
7. update `calibration.as_of` when judgment fields are recalibrated
8. run status validation and tests

Do not mark work mature because it compiles. Do not increase completion without
new evidence. Do not remove a blocker without recording the evidence that
closed it.

## Validation

```bash
cargo status-validate
cargo test --locked --profile lean --test project_status_tdd --test project_status_inventory_tdd
```

`validate` checks metadata and referenced paths. It does **not** replay
saved reports or rerun historical Linux trials. The inventory suite checks
the CLI baseline and [route ownership](../tests/project_status_inventory/protocol_capability_map.rs):
scoped TCP and product UDP have distinct observer cells, validation peers
belong to Linux validation, and prepared IR cases to runtime reconstruction.
One report can support more than one route. Use the separate
[host tests](development.md#saved-evidence-iteration) to exercise the policies.

`validate` also loads the Leserpent GUI function-chain catalog, verifies every
source anchor, and reports its operation count, chain count, and target score.
The `gui` view separates target and bridge frontends so renderer conformance or
a working 1.x Web console cannot silently satisfy 2.0 product closure.

Use [`lese`](leserpent-gui-function-chains.md#lese-action-parity) for the
100% action-parity target. It lists product mappings, separately audited
desktop actions, gaps and excluded GUI observations. `validate --json`
includes `lese_product` and `lese_desktop`: a valid inventory can still
have unmapped operations. Neither ratio is the GUI chain score, an execution
permission or an end-to-end test result.
The [native product profile](leserpent-product-lese.md) adds 17 mappings
to the original nine. Filter product rows by `binding.profile == "product"`
before comparing them to `leserpentd --product-catalog`. Five are reads;
twelve require human decisions. A native and a Web entry for session
preparation count as one product operation, not two.
In `lese --json`, `desktop_groups` measures the selected workflow groups
within `desktop_areas`. A complete group does not imply a complete area.
The review inventory covers conditions, comparison, handoff,
[`review-protocol`](../apps/leserpent-lese/README.md#protocol-review),
source selectors, progress and the planner. The desktop's ten
`request_*` bindings carry `requires_human_confirmation: true`; the text
view marks these `[human confirmation]`. An approval request is not approval,
and a source selection is not a read. The eight protocol actions are
registered in source and [checked in local macOS builds](../project/status/evidence/leserpent_protocol_review_20270101.json).
Seven take one string
`parameter` named `value`; `review.diagnose()` takes none. A report slot or
side is an argument, not another operation. Alias, revision, daemon and
instance selection use ordered `parameters` (side, value) instead of
the single `parameter` field.

Status validation rejects unknown dimension references, duplicate or non-canonical
cell IDs, missing contracts, incoherent maturity/completion pairs, invalid
calibration metadata, missing present evidence, unknown dependencies,
self-dependencies, dependency cycles, and unsupported schema versions.
It also rejects architectures without a coverage manifest, duplicate
requirements, missing source documents, unknown or cross-architecture cell
mappings, empty mappings, and orphan cells. Coverage sources are deliberately
architecture-specific: the canonical blueprint owns the system topology and
Gewyvern Core and shared native foundations, the GewyLang system page owns the
protocol-language shelf, the released Leserpent architecture owns its stable
boundaries, the historical roadmap retains delivery-gate evidence, and the
sidecar collaboration contract owns Etragon. The reader catalog, compiler
profile, CLI recipes and rule-host contract narrow those boundaries for the
offline checks; they do not change the release gates.

## Relationship To Roadmaps

The [root roadmap](../ROADMAP.md) chooses direction. The
[Leserpent 2.0 roadmap](leserpent-2-roadmap.md) defines delivery gates. The
status tensor records where each concrete architecture-module-feature cell is
relative to those gates.

When they disagree:

1. implementation evidence determines current reality
2. the tensor must be corrected
3. the roadmap may then be adjusted

This prevents aspirational text from silently becoming reported progress.

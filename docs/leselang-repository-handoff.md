# Leselang Repository Handoff

The native language foundation now has a separate local repository named
`leselang`, licensed under MIT. The normal layout is sibling checkouts:

```text
dev/
  gewyvern/   # product, reference host and compatibility baseline
  leselang/   # native language foundation
```

## Current Version

**Gewyvern 2.10.1.** All three Cargo graphs below pin
[LeseLang 0.5.3](https://github.com/Team-silvortex/leselang/tree/4bf946f7304e55247e1cd7b174502834cfd5a697)
at `4bf946f7304e55247e1cd7b174502834cfd5a697`. This is the `source_revision`
from upstream [project/version.json](https://github.com/Team-silvortex/leselang/blob/6c95868683adb6801d395b7c00cdc4ba7758d003/project/version.json),
also listed in [docs/versioning.md](https://github.com/Team-silvortex/leselang/blob/6c95868683adb6801d395b7c00cdc4ba7758d003/docs/versioning.md),
not the later commit that registered it. The pin identifies source, not an
upstream release or registry publication.

**2.10.0 source baseline.** Gewyvern commit `6ca1d3a2` pins
[LeseLang 0.5.2](https://github.com/Team-silvortex/leselang/tree/18e6d83c0eacebb96969839f1cd5e781ce6d22a5).
Updating a checkout does not change an already installed desktop app.

**2.9.8 source baseline.** Gewyvern commit `1ded9f18` pins [LeseLang 0.5.1](https://github.com/Team-silvortex/leselang/tree/7e864cd7b05cdbe26a2fa516f19ab72f2d561539)
at `7e864cd7b05cdbe26a2fa516f19ab72f2d561539`. Its verification records
do not cover LeseLang 0.5.2.

Normal builds do not need a sibling checkout.
Git commits and pushes remain user-managed in the independent repository.

| Cargo graph | Packages locked to LeseLang 0.5.3 in this checkout |
| --- | --- |
| [Product](../Cargo.toml) | Syntax, runtime-core and HIR-core. Local HIR/VM compatibility facades still use the product version. |
| [Read-only Hub and comparison rules](../apps/leserpent-lese/Cargo.toml) | All five language packages including the native HIR and VM. The host runs in a separate process. |
| [Product HIR test fixture](../tests/fixtures/leselang-product-hir-boundary/Cargo.toml) | The same five native packages alongside the product HIR. The fixture's own `0.0.0` is a non-publishable test package, not a language version. |

The [local 0.5.3 checks](../project/status/evidence/leserpent_leselang_053_20270101.json)
compare the reviewed source inventory with Cargo's checkout. None of the
185 inventoried language files changed. Two of 171 Rust consumer files
changed: the catalog agent process example and its tests. This is not an
upgrade of a previously installed app or a change to its permissions.

With the same desktop code and different pins, both macOS arm64 builds
returned the same ordered actions, statuses and windows for 365 requests.
The subsequent UI fixes added one observation to check the difference
between a missing desktop helper and a missing optional reader. With either
packaged Lese reader the CLI located the invalid escape at line 2, column 3
without losing the timeline. The [restart check](development.md#leserpent-session-comparison)
uses a private profile and the previous build's own helpers.

Separately, an unmodified 2.10.0 source build saved the review. Both new
bundles restored it, checked only the new cutoff gap for unchanged inputs
and rechecked the recorded interval when B was replaced at the same path.
A further restart left no checks pending. These were timeline checkpoints,
not protocol report inputs or an installed-app upgrade.

The [local 0.5.2 trial](../project/status/evidence/leserpent_leselang_052_20261230.json)
used a private macOS arm64 build based on `1ded9f18`, not an installed 2.9.9
update. For an invalid escape after a line break and two Unicode characters,
the diagnostic moved from the opening quote (1:13) to the escape (2:3).
The packaged reader and CLI agreed. The desktop takeover probe matched the
output of an earlier trial. That trial used the 0.5.1 pin, not the unmodified
2.9.8 desktop.

The original 2.9.8 desktop saved three private test profiles. The private build
opened each with reversed file selections, then restored and reread the
saved pair. Editing the cutoff before or after the handoff kept the
confirmed interval. Replacing B at the same path required a fresh check,
even though the run ID and 19 ms overlap still matched. This tests the
review checkpoint, not an application installer or a live service.

The original MIT-licensed 0.1.0 cutover at
`5f86dfb8dd79a28986fe5eb4cbfe6b044796f935` remains the source of the
historical migration fixtures, not the active dependency.
Machine-readable handoff state lives in
[`project/leselang-repository.json`](../project/leselang-repository.json).
The [local bootstrap proof](fixtures/leselang_repository_bootstrap_macos_arm64_20261028.json)
records independent test runs, product-core handoff checks and explicit non-claims.
Its `remote_created = false` describes the earlier bootstrap checkpoint; current
remote ownership and public visibility are recorded in the handoff state above.
The [pinned product cutover proof](fixtures/leselang_product_cutover_macos_arm64_20261028.json)
records the actual Git identity, compatibility tests, local TLS roundtrip, source
snapshot comparison and upstream CI result. It does not claim a new main-repository
remote CI run before these changes are committed and pushed.

The earlier local product handoff probe copied unmodified product Rust sources
into an isolated workspace and pointed their three shared-core dependencies at
the native repository. It is historical compatibility evidence, not proof of the
final pinned Git dependency, a live GUI run or all daemon/CLI integration.

## Source Owners

The new repository contains `leselang-syntax`, `leselang-runtime-core`,
`leselang-hir-core`, native `leselang-hir` and native `leselang-vm`, plus the
separate consumer, examples, pinned lockfiles, toolchain, MIT LICENSE and CI.
Default and all-features builds have no product profile or SQLite dependency.
Native foundation development belongs there from this point forward.

Gewyvern retains `leserpent-hir`, `leserpent-vm`, command/host-contract/UI/observe
adapters and the old product-enabled HIR/VM compatibility entry points. The
frozen acceptance snapshots are retired: the three local core directories contain
only navigation READMEs, remain excluded from the workspace and cannot be built.
`tests/leselang_repository_tdd.rs` checks the complete reviewed source inventory,
byte lengths and hashes against the actual Cargo-resolved upstream.
Do not develop divergent native implementations or overwrite the new repository
with another export. The old source exporter is retired; historical checkpoint
records remain evidence, not a second release or development workflow.

The source baseline was the working tree at HEAD
`784e4aac7ca622497de40333ab1d4ade5787f84d` (`2.5.5`), including pending product
acceptance-ownership changes. The source Cargo package version was 2.5.0;
independent Leselang starts at 0.1.0, without changing Gewyvern's product version
or runtime protocols. The new repository retains source
inventory/provenance and deliberately keeps `publish = false` until a release
is prepared. Original copyright attribution is preserved.

## Dependency Cutover

The root workspace dependencies and lockfile select one immutable source identity
for syntax, runtime-core and HIR-core across every product adapter. The separate
product-HIR fixture pins the same identity in its own lockfile. Equal Rust type
names from different package identities are not equal types: the gate rejects
duplicate, local, mutable-revision and wrong-version copies.

Product compatibility facades remain here while callers migrate deliberately.
Do not enable old product features on the new native facade packages. Product
HIR/VM/command tests, facade identity/recovery tests and no-SQLite profiles verify
the boundary. Native package tests and lints run in the independent repository;
Gewyvern CI runs the pinned-source gate and `cargo dev check leselang`, which reads
the actual Cargo-resolved Git checkout rather than rebuilding a source export.

To update Leselang, review an upstream commit, update all exact pins and lockfiles,
and explicitly review the source inventory, hashes, documentation evidence and
consumer acceptance map for that commit. Run the source gate, product tests and
independent product-HIR fixture before committing. Never bypass a hash mismatch
by weakening the gate or copying upstream sources back into this repository.
A sibling-directory dependency alone is not releasable.

## Product Compatibility Cleanup

The [consumer cleanup proof](fixtures/leselang_product_compatibility_cleanup_macos_arm64_20261028.json)
records the initial dependency checkpoint. The earlier cutover proof above retains
its original manifest hashes and results rather than being silently restamped.

Root tutorial and fuzz tests now depend directly on `leserpent-hir` and
`leserpent-vm`. They still exercise the independent parser with the real product
lowering and continuation codec, but no longer rely on local language facades.
The dependency gate inspects all product dependency kinds, including optional,
renamed, dev and build edges. Only the old VM-to-old-HIR compatibility edge remains
allowed; no product or root-test consumer may grow a new legacy dependency.

The separate `tests/fixtures/leselang-product-hir-boundary` workspace now imports
the native 0.5.3 HIR and VM packages from the same pinned revision, with ordinary
defaults, rather than testing a default-free local facade. It checks shared IR
identity, canonical/wire roundtrips, product authority/cold-operand checks and
the native VM's original fuel, scope revocation and sticky cancellation.

Local compatibility packages and their own conformance suites have not been
deleted. Core source snapshots are retired, but retiring compatibility packages
still requires migrating their specific API acceptance
obligations; removing ordinary product consumers does not close that gate.
`leselang-command`, `leselang-ui`, `leselang-observe` and `leselang-host-contract`
remain product adapters regardless of their historical prefix.

### Compatibility Verification Boundaries

| Entry | Configuration | Obligation |
| --- | --- | --- |
| Local `leselang-hir` | No default features | Legacy native imports, core identity, foreign-host contracts and product-exclusion compile-fail docs |
| Local `leselang-hir` | Default product profile | Released product API and `product_identity` re-export checks |
| Local `leselang-vm` | No defaults / product memory / default SQLite | Distinct native, memory-only product and durable legacy API paths |
| `leserpent-hir` / `leserpent-vm` | Product-owned profiles | Actual lowering/evaluation, frozen migration outcomes and product policy |
| Pinned native consumer and separate boundary fixture | Their own locked workspaces | Independent public packages and cross-repository integration |

The native-only local HIR suite runs once in the integration job. Eight former
per-target invocations used the identical configuration and are now covered by
that complete run; their test sources and registered targets remain unchanged.
`language_independence_tdd` rejects filtered/compile-only replacements and repeat
invocations, verifies that the covered targets remain runnable without required
features, and retains product-specific oracle gates. The full workspace job still
checks all features, which is a different API configuration, not a replacement
for native-only compile-fail tests. This consolidation does not retire either
facade or claim native durable-recovery completion.

## Pinned Consumer Verification

The [pinned consumer proof](fixtures/leselang_pinned_consumer_macos_arm64_20261104.json)
records this tool/CI migration separately from the unchanged dependency cutover.

`cargo dev check leselang` verifies the product's three shared cores and all
five native identities in both the Hub and test fixture against the handoff pin.
Only the upstream consumer has a development dependency on `leselang-interface`.
Its two supporting packages must resolve in the same checkout under
`packages/rust`. This does not enable generated bindings in the product. The check then
validates and executes the native HIR library's private tests and the separate
`consumer/` workspace from that exact Cargo checkout, followed by the product compatibility fixture, strict lints and five
native example modes. It does not depend on a sibling checkout or copy/rewrite
sources. Identity, product-feature and dependency checks precede test execution;
an unavailable offline dependency is an error, never a fallback to an old snapshot.

Both consumers share the existing Cargo target directory and `lean` profile.
`--dry-run` checks metadata and prints stages without running the tests or lints.
The workflow does not delete caches. Upstream owns the native workspace's full
test matrix; this product-side gate checks its actual upstream consumer and our
integration, rather than a regenerated product-versioned language workspace.

The first migration removed the exporter from CI and checked twelve upstream
acceptance files. Its proof above keeps that original scope and result count.

## Exporter Retirement

The [retirement proof](fixtures/leselang_exporter_retirement_macos_arm64_20261104.json)
records the replacement acceptance map, complete local checks and verified removal
of the unmodified old generated 2.3.0 source directory. Earlier proofs remain intact.

The old source exporter and its manifest rewriting, source copying, publication
and disposable-cache machinery are removed. The retired `package leselang`
command explains the replacement and exits without writing output; it does not
silently run a different task. Development and release ownership stay upstream.

The initial `tests/support/leselang_upstream.rs` acceptance map covered all
39 inherited consumer test targets, two recovery helpers and the native example,
plus upstream's repository-boundary suite. It verifies their recorded size/hash
and requires the exact registered test inventory. The
native/VM/language gates read this source and metadata rather than exporter text.
Product-only support and benchmark exclusion are checked against actual upstream
directories and targets. No test bodies are copied or rewritten by the verifier.

Exporter-only publication tests are obsolete because publication no longer exists
here. Historical verification records retain their original hashes, versions and
flags, including the earlier `source_exporter_retired = false`. Current cleanup
state is in the handoff JSON. The retirement proof predates core snapshot removal
and retains its original flags. Compatibility facades remain; full VM acceptance
is not promoted by removing this tool or the later source copies.

## Core Inspection Ownership

Language architecture, native HIR/VM profile and safety gates now read native
core files from the actual Cargo-resolved checkout, through
`tests/support/leselang_upstream.rs`. All three cores must share the reviewed
repository, exact revision, version and checkout; duplicate/local/mutable or
split-checkout identities reject before inspection. Missing upstream files do not
fall back to frozen snapshots or a sibling checkout. Product adapters and the
local compatibility facades are still inspected here, not redirected upstream.

The three frozen core `Cargo.toml` files are removed. They were obsolete inherited
manifests outside the workspace, not independent build entries. Source/test copies
have since been removed with their evidence preserved by the inventory below. Old proof
records retain their original manifest hashes. Current source-inspection scope is
tracked in the handoff JSON, with positive/negative routing and identity acceptance
in `tests/leselang_source_ownership_tdd.rs` and the pinned-integration CI job.
This does not retire compatibility APIs, change a dependency pin or promote full
runtime acceptance. Snapshot retirement preserves the original evidence rather
than discarding checks. Runtime documentation ownership is migrated separately below.

## Migration Oracle Retirement

The old HIR `migration_oracles` target and its computation support wrapper are
removed. They compiled 64 native modules as local test code to access private
kernels. The complete 121-test inventory is preserved in the
[owner map](../crates/leserpent-hir/tests/fixtures/migration-boundaries/ownership.json):
93 checks already belong to the product HIR library, 25 belong to the native HIR
library, and three compare the scalar/fold/loop product boundaries.

Before removal, all 6,912 boundary observations were compared against the live
product, then their frozen results were recorded with source/revision provenance.
Product unit tests now compare complete results, ordered diagnostics, node counters
and remaining scope through the real external core. The original source forms and
budget/depth matrices remain in Rust. Fixture hashes, unique case ownership and
complete case consumption are checked; there is no auto-update or capture mode.
See the [recorded baseline rules](../crates/leserpent-hir/tests/fixtures/migration-boundaries/README.md).

`cargo dev check leselang` additionally runs `leselang-hir-core --lib` in the exact
resolved upstream workspace, retaining the old native checks without recompiling
snapshots in this repository. The captured owner runs passed 97 product and 29
native library tests; subsequent baseline-reader checks are additive. Product
workspace source-inclusion guards prevent restoring the old coupling. The later
snapshot retirement also replaces byte-copy comparisons with recorded-source checks.
No private native API, runtime behavior, dependency pin or full-VM claim changes.

## Runtime Documentation Ownership

The duplicated runtime-core manual is retired. Its local README is now a short
navigation page, not a native package guide. The original detailed acceptance
notes already live in upstream `docs/provenance/runtime-core-baseline.md`.
Before removal, the complete Boundary-to-Standalone-Package-Check body was checked
byte-for-byte against that archive; later product cutover notes remain here.

All 17 historical semantic documentation checks now read the original archive
from the actual Cargo-resolved pinned checkout. The handoff JSON records its
path, revision and SHA-256. The reader rejects a changed hash, mutable/different
revision, substitute path or missing upstream file, with no local/sibling fallback.
Current product ownership and extraction-status checks still read local guides,
not old upstream prose. The status tensor links the metadata and executable
documentation gate alongside the navigation page; no maturity score is promoted.

Historical provenance is not current build guidance. It deliberately retains
the original checkpoint's package commands and extraction status. Use the pinned
native README for upstream checks, and `cargo dev check leselang` for product
integration. A new dependency pin must review the documentation evidence together
with source/API compatibility; do not silently copy a new manual back here or
regenerate its expected hash during tests. Earlier proof files remain unchanged.

## Status Source Inventory

Status schema v4 separates local files from pinned upstream source evidence. The
[source inventory](../project/status/leselang-source-inventory.json) records all
185 native core source/test files with exact byte lengths and SHA-256. Its initial
capture checked the entire retained inventory byte-for-byte against the actual
Cargo-resolved revision before recording it. All 303 current status references
to 161 of those paths now name this inventory, keeping their original path, kind
and state rather than collapsing them into one generic handoff link.
The old syntax-directory source reference also becomes an explicit `src/lib.rs`
entry, for 304 inventory references in total; a directory left with only a README
cannot stand in for implementation evidence.

The status validator checks local inventory metadata without fetching source,
running Cargo or probing a sibling repository. The source-owner gate checks the
handoff identity and complete evidence routing; the repository gate independently
checks all 185 paths/hashes against the resolved upstream tree, including additions
and removals. See the [evidence protocol](project-status-system.md#external-source-evidence)
for bounds, failure behavior and the distinction between recorded identity and
actual test execution. The remaining consumer comparisons were migrated separately
below. A pin update does not change the maturity score or historical verification results.

## Core Snapshot Retirement

All 166 local core source/test files are removed after a final full path/byte/hash
comparison with the recorded inventory and resolved upstream. Their original
2,004,299 bytes are no longer duplicated here. Three short navigation READMEs keep
old directory links useful, but no manifest, Rust source or nested backup tree may
return. The repository gate checks both this retirement and the entire upstream
inventory, including unexpected additions or missing files.

The five remaining runtime-source identity checks now verify recorded hashes.
The initial consumer migration compared executable bodies against native-core
originals and retained local facade tests. The independent consumer inventory
below replaces that last live-template dependency without removing test targets,
fixture bodies, type-identity checks or execution stages.

The open-source core policy names immutable public source URLs for the three
external cores and verifies the actual Cargo packages' MIT license metadata.
Navigation directories alone cannot satisfy that source-availability check.
Local facade/API retirement remains separate work; this cleanup does not change
syntax, runtime behavior, dependency identity or complete-VM acceptance.

## Independent Consumer Acceptance

The [consumer source inventory](../project/leselang-consumer-inventory.json)
records 171 Rust files for LeseLang 0.5.3: 107 files for the 53 test targets, 10
example targets and support modules, plus 64 shared conformance bodies
under `fixtures/rust`. Three examples, including `native_counter`, now
share their sources with `crates/leselang-vm/examples`. The verifier checks
Cargo's target name, kind and source path, including these shared files.
The initial 43-file acceptance snapshot remains historical evidence; no
source body is copied into the product.

Upstream acceptance now checks that inventory's repository/revision, file size,
SHA-256 and registered Cargo targets. It no longer uses mutable local HIR/VM test
bodies as templates. Local compatibility suites still run through their released
import paths; matching old source text is not a reason to delete those suites.
The two repositories can evolve their tests independently, while a native pin
upgrade still requires explicit inventory review and actual consumer execution.

The bounded reader rejects missing, modified, oversized, unrecorded or symlinked
files, including symlinked parents, and has no local-copy fallback or auto-update
mode. The source-owner tests also prove that changing or removing a local template
does not affect pinned native acceptance. Refreshing the inventories does not
promote the full VM or replace the recorded migration results.

## Separate Acceptance Gates

Repository bootstrap and complete runtime acceptance are different milestones.
Complete two-host language parity, host-neutral durable graph recovery and full
reference wire/authority/GUI/CLI parity remain open. The embedding tensor remains
developing; `complete_vm` and `full_extraction_gate` are not promoted. Historical
checkpoint flags and missing planned evidence remain unchanged.

## Product Cleanup Closeout

Post-split product integration cleanup is complete within this repository's
boundary. This does not mean all future native VM capabilities are complete.
The machine-readable `product_cleanup` record names the retained compatibility
packages, product adapters, guard and next validation phase.

The pinned native packages have no sibling checkout or in-tree implementation
requirement. Production consumers and root integration tests no longer import
the local HIR/VM facades; only the old VM-to-old-HIR compatibility edge remains.
Those facades preserve
released paths and keep their own acceptance suites. The old HIR's direct syntax,
runtime-core and serde imports are test-only, while its public types still come
from the same native/product owners. The VM facade's duplicate runtime serde/JSON
dependencies are also removed; its fixture codecs remain dev-only. Optional
product test dependencies remain feature-gated so native-only acceptance does
not pull in the product stack.

`leselang-command`, `leselang-host-contract`, `leselang-observe` and `leselang-ui`
are intentionally product adapters despite their historical names. Renaming them
or deleting legacy APIs is not required to finish this cleanup. The repository
gate traverses resolved normal/build package IDs, including aliases and
target-specific edges, to keep Gewyvern's own runtime free of Leselang/Leserpent;
dev-only integration tests remain permitted.

The next mainline task is [Gewyvern capability field validation](field-validation.md#post-split-handoff),
not another round of source extraction. Native full-VM parity, legacy API removal
and crates.io publication remain independently scoped work. Local dependency,
compile and contract checks do not count as real Linux attach, target-lab,
resource-pressure or multi-host evidence, and no such result is implied here.

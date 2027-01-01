# Development Guide

Use this page when you need the current contributor workflow for `gewyvern`.

This page is intentionally a durable contributor guide. It focuses on:

- local orientation
- test workflow
- where different classes of tests live
- how to approach changes without drifting the runtime

This page is not the best first stop for:

- the top-level docs map
- the system architecture
- language or fragment semantics

For those, use:

- [Documentation index](index.md)
- [System architecture](system.md)
- [GewyLang DSL](dsl.md)
- [eBPF fragments](fragments.md)

## Role In The Shelf

Treat this page as the contributor workflow shelf.

Use it when the question is:

- how should I approach a change in this repository?
- what is the default test discipline?
- where do different classes of tests and runtime invariants live?

Do not use this page as:

- the short command reference
- the script routing map
- the packaging or Linux eBPF deep-dive page

For those, use:

- [CLI recipes](cli-recipes.md)
- [Native validation commands](script-entrypoints.md)
- [Packaging](packaging.md)
- [Headless Linux](headless-linux.md)

## Companion Shelves

- [CLI recipes](cli-recipes.md)
  for the compact command shelf
- [Headless Linux](headless-linux.md)
  for Linux-only eBPF bring-up and validation
- [Module boundaries](module-boundaries.md)
  for source ownership when a change crosses subsystems

## Quick Start

Recommended reading before changing code:

- `README.md`
- `docs/index.md`
- `docs/system.md`
- `docs/dsl.md` or `docs/fragments.md`, depending on the change
- `docs/headless-linux.md` when the change touches real eBPF attach/runtime work

The shortest practical orientation path is:

1. `README.md`
2. `docs/index.md`
3. `docs/system.md`
4. `docs/dsl.md` or `docs/fragments.md`, depending on whether the change is language-facing or runtime-facing
5. `docs/module-boundaries.md` when the change crosses runtime reconstruction or reporting paths

Check the complete local toolchain and checked packaging inputs:

```bash
cargo dev doctor
cargo dev version check
```

Check the pinned independent Leselang dependency and product boundary:

```bash
# On a cold cache: prepare product and pinned upstream lockfiles before offline checks.
cargo fetch --locked
cargo fetch --locked --manifest-path apps/leserpent-lese/Cargo.toml
cargo fetch --locked --manifest-path tests/fixtures/leselang-product-hir-boundary/Cargo.toml
cargo dev check leselang --fetch-only
cargo dev check leselang
cargo dev check leselang --dry-run
```

This Rust workflow resolves the exact Git source/version from locked, offline Cargo
metadata, checks the shared cores and all five native package identities
in the independent Hub and HIR fixture graphs, then runs the upstream
consumer's tests/lints and native examples plus the product-HIR boundary fixture.
It uses the existing Cargo target directory with the `lean` profile. No sibling
checkout, source export, temporary build cache or rewritten manifest is needed.
`--dry-run` still checks metadata but does not compile or run tests/examples.
On a cold cache the first three fetches let Cargo locate the pinned checkout
offline. They do not cover the independent lockfiles in that checkout.
`--fetch-only` fetches the upstream workspace and consumer with `--locked`,
then checks that both resolve offline before the test jobs start. No test
falls back to a local snapshot or an online metadata request.
Native workspace development and its full test/lint matrix belong upstream.

The five independent crates are `leselang-syntax`, `leselang-runtime-core`,
`leselang-hir-core`, `leselang-hir` and `leselang-vm`. Their implementation and
release tooling belong to the independent repository. The old
`cargo dev package leselang` source exporter is retired; it no longer writes
workspaces, projects product versions onto language manifests or cold-builds a
second copy. Old export records remain historical evidence, not current commands.

Product execution acceptance belongs to `leserpent-vm`; legacy API checks remain
in the facades. Shared product-side acceptance helpers resolve the pinned upstream
consumer, verify recorded native core/consumer hashes, and check registered targets.
Local facade suites run independently and are no longer upstream source templates.
Architecture/profile/safety inspections follow the pinned native core checkout;
product adapters and compatibility APIs still resolve locally. Former core
directories contain navigation only; source/test snapshots and manifests are retired.
The file inventory preserves their exact provenance without retaining another
implementation. The old HIR migration harness is retired: product
boundaries use recorded complete outcomes, and the pinned check executes the
native HIR library's own tests without copying its source into this workspace.
Historical runtime documentation checks also read the pinned upstream archive,
with a reviewed path/revision/SHA-256 in `project/leselang-repository.json`.
The local runtime-core README is navigation only; missing or modified upstream
documentation fails rather than falling back to an older manual.
Status v4 source evidence references a pinned file inventory, not local core-file
existence. The upstream identity gate checks all recorded hashes; status queries
themselves need no Cargo cache or network. Native consumer acceptance uses
`project/leselang-consumer-inventory.json`; remaining facade test bodies still
belong here and may evolve without forcing an upstream source-text update.
See the [acceptance owner map](monorepo-stack.md#acceptance-owners) before choosing
where a new test belongs, and the [repository handoff](leselang-repository-handoff.md)
for current cleanup state.

The [product-side cleanup boundary](leselang-repository-handoff.md#product-cleanup-closeout)
is closed. Legacy API retirement and future native VM capabilities remain separate
work; the mainline now moves to [Gewyvern capability field validation](field-validation.md#post-split-handoff).

Before cutting a release, use `cargo dev version check` to verify that Cargo,
.NET, lockfiles, public docs, and the status checkpoint still agree on one
product version. Preview a deliberate version change before applying it:

```bash
cargo dev version set 2.10.1 --dry-run
```

Removing `--dry-run` applies the update transactionally. CI also compares a
`MAJOR.MINOR.PATCH` commit title (with or without a leading `v`) to the actual
workspace version. A commit title alone does not set the version.
The command does not create a Git tag or rewrite retained historical evidence.
In particular, a retained macOS preflight report keeps its recorded product
version and binary hashes. Current-version gate tests use temporary synthetic
inputs; release validation still requires a fresh report for the actual bundle.

For a new minor line, add its maintenance note and select it as the only
active row in the [release history](history/index.md). The version tool updates
local product dependencies in the isolated Leselang consumer's lockfile, but
preserves the consumer's own version and the upstream pin. Verify both the consumer and the public
version surfaces before packaging:

```bash
cargo metadata --manifest-path tests/fixtures/leselang-product-hir-boundary/Cargo.toml --locked --format-version 1 > /dev/null
cargo dev version check
cargo test --locked -p gewyvern --test version_posture_tdd
```

When testing on a Linux host that already has Gewyvern installed, run
`GEWY_SHARE_ROOT="$PWD" cargo test --workspace --all-features --locked`
from the checkout root, as CI does. Otherwise a test may read older protocol
packages under the system share directory instead of the ones being tested.

Type-check the Rust workspace without code generation while incrementally
building the managed stacks in parallel:

```bash
cargo dev check
```

Use this as the normal edit loop. Build runnable Rust binaries, the Leserpent
control service, and Avalonia desktop in parallel when an executable is
needed:

```bash
cargo dev build
```

The native workflow always uses Cargo's lock file. Development and test
profiles retain line tables for backtraces while omitting variable-level debug
information, reducing Rust code generation, link time, and cache size. Set
`CARGO_PROFILE_DEV_DEBUG=2` or `CARGO_PROFILE_TEST_DEBUG=2` temporarily when a
full debugger session needs local variables. Development builds retain
incremental compilation; test builds disable it to avoid accumulating large
compiler-state caches across the workspace's many test targets and patch
versions. Cargo still reuses compiled dependencies and unchanged test binaries.
Set `CARGO_PROFILE_TEST_INCREMENTAL=true` temporarily for a focused test-edit
loop if faster recompilation matters more than disk usage.

For disk-constrained, focused validation, use the opt-in `lean` profile:

```bash
cargo test --locked --offline --profile lean -p leselang-hir --test catalog_source
```

It omits debug information and incremental compiler state and strips linked
symbols while retaining debug assertions and overflow checks. Use the default
test profile for symbolized backtraces and profiling. Outputs live in
`target/lean/`; default development/test and release profiles are unchanged.
Choose one profile for an iteration loop rather than repeatedly building the
same targets in both modes.

The workflow reuses a fresh .NET assets graph with `--no-restore`, performs a
locked restore when project or lock inputs changed or an expanded NuGet package
was removed, and reports each stage's elapsed time. A successful restoring build
records a content-bound confirmation under each project's `obj/`, so NuGet's
unchanged asset-file timestamps do not trigger another restore on every edit.
Development builds check the development lock graph independently of the
NativeAOT release graph.

Desktop `check` and `build` opt into `LeserpentUseHostRuntime=true`: macOS arm64
and Linux x64 builds copy only the current host's native libraries while keeping
the portable locked restore graph. Direct framework-neutral builds and the
NativeAOT packaging workflow retain their existing behavior. Narrow an iteration
with `--scope core`, `--scope control`, or `--scope desktop`; both `check` and
`build` accept `--restore` or `--dry-run`, while only `build` accepts
`--release` for optimized output.

Protocol runtime IR coverage intentionally uses one Cargo integration target.
Add cases under `tests/protocol_runtime_cases/`, register the module in
`tests/protocol_runtime_ir_tdd.rs`, and run one family with a module filter:

```bash
cargo test --test protocol_runtime_ir_tdd syslog_protocol_runtime_ir_tdd::
```

Do not place another `*_protocol_runtime_ir_tdd.rs` file directly under
`tests/`: Cargo would treat it as another crate and repeat code generation,
fixture compilation, and linking.

Protocol behavior tests use the same pattern: register modules from
`tests/protocol_behavior_cases/` in `tests/protocol_runtime_tdd.rs`. The
shared target replaces the nine standalone `<family>_protocol_runtime_tdd`
targets. Historical evidence still names the files used for each original
run. To rerun one family, use its module name instead:

```bash
cargo test --profile lean --locked -p gewyvern --test protocol_runtime_tdd mqtt::
```

Protocol registry coverage follows the same layout. Its 52 protocol/gap
modules live under `tests/protocol_registry_cases/` and are registered in the
existing `tests/protocol_registry_tdd.rs` target. The consolidation retains all
407 registry tests while eliminating 52 separately linked test executables.
Keep new protocol cases on that shared target and use a module filter for
narrow runs:

```bash
cargo test --test protocol_registry_tdd dns_protocol_registry_tdd::
```

Package or atomically install the Linux x86-64 Leserpent control service:

```bash
cargo dev package control
cargo dev deploy control
cargo dev deploy control --reuse --no-start
```

The control workflow builds NativeAOT and Rust payloads in parallel, publishes
through a pending directory, and writes an exact SHA-256 inventory before
replacing the managed artifact. `--reuse` never trusts a directory by name:
it revalidates the version, executable formats, manifest, and every listed file
before installation.

Package or install the macOS arm64 desktop app through the same native entry:

```bash
cargo dev package desktop
cargo dev deploy desktop --launch
```

Those commands create a local ad-hoc bundle by default. A formal Apple release
must supply `--identity 'Developer ID Application: ...'` and
`--notary-profile PROFILE` together. That mode runs strict readiness preflight,
signing, notarization, stapling, and Gatekeeper verification against a pending
bundle; the published artifact is replaced only after every stage succeeds.
Never pass an Apple password or API private key to this workflow. The notary
profile is resolved from the current user's Keychain.

Run the demo binary:

```bash
cargo run
```

Run JSON demo output:

```bash
cargo run -- --demo both --json --summary-only
```

Run the full test suite:

```bash
cargo test --workspace
```

Inspect and validate the architecture-module-feature project status:

```bash
cargo run --bin gewyvern_status -- summary
cargo run --bin gewyvern_status -- validate
```

The status protocol and update rules live in
[Project status system](project-status-system.md).

Run the primary TDD acceptance loop:

```bash
cargo tdd
```

Run a single scenario while iterating:

```bash
cargo tdd-one freeze_excludes_facts_beyond_lateness_cutoff
```

## Saved Evidence Iteration

When editing a bundled `.gewy` policy, start with the reader name, not a
file path. With dependencies cached these commands work offline:

```bash
cargo dev check evidence mqtt
cargo dev check evidence
```

The first command compiles just the MQTT rules in memory. The second also
checks the [reader catalog](../src/evidence/catalog.rs) for missing module
files, unregistered library/CLI file pairs and unlisted `src/evidence/*/*.gewy`
files. Neither command builds the product, updates generated host files or
runs a capture. Every registered reader has a bundled policy. Unknown names and
paths are rejected; a file on disk does not register itself.

The preflight does not type-check generated Rust. Test the real host next:

```bash
cargo dev test evidence mqtt
cargo dev test evidence
```

The first command selects the MQTT library target, **not** a test-name
filter on the product. It runs the generated-vs-source checks and host unit
tests without linking the CLI. The second selects the shared library and all
14 policy hosts. Valid selectors in CLI order are `dns`, `http`, `http2`,
`grpc`, `otlp`, `redis`, `postgres`, `mysql`, `memcached`, `mqtt`, `kafka`,
`amqp`, `nats` and `smtp`. Both use locked,
offline Cargo tests in the lean profile. To pass extra test options directly:

```bash
cargo test --locked --offline --profile lean -p gewyvern-evidence-mqtt --lib
```

With the same target directory, features, toolchain and profile, Cargo reuses
sibling hosts after a change to one reader's Rust or `.gewy` file. This uses
package fingerprints even with per-crate incremental compilation disabled in
`lean`. Shared code, the catalog or the compiler can invalidate several hosts.
The product keeps the CLI and adapters for the validated UDP window (DNS),
ordered HTTP/2 projection (gRPC) and validated transport links (OTLP). The
hosts never compile each other. A full product build still rebuilds affected
dependents and relinks the binary.

To audit isolation, warm the **whole** group, edit a single host's rule or
Rust file, then repeat this same command:

```bash
cargo test --locked --offline --profile lean --lib -p 'gewyvern-evidence*' -v
```

Expect `Compiling` for that host and `Fresh` for its siblings and the shared
library. All tests still run. A third run without edits should rebuild none.
For automation, inspect the `fresh` field on `compiler-artifact` records with
`--message-format=json-render-diagnostics` instead of relying on wall time.

Keep the saved-report and CLI checks before shipping. They test the actual
product, not just the host:

```bash
cargo test --locked --profile lean -p gewyvern --test mqtt_evidence_tdd
cargo test --locked --profile lean -p gewyvern --test machine_error_contract_tdd evidence_cli::
cargo test --locked --offline --profile lean -p gewyvern --test http_tdd --test http2_evidence_tdd --test grpc_evidence_tdd --test otlp_evidence_tdd
```

`cargo tdd-all` includes both the product and the extracted host packages.
Plain `cargo test -p gewyvern --lib` does not run dependency unit tests.

The Wasm library excludes native evidence readers. A Playground Wasm build
does not compile their policies and is not a substitute for these checks.

See [adding a reader](architecture-blueprint-modules.md#saved-evidence)
for the module boundaries and [the host contract](gewylang-contract.md#saved-evidence-host)
for the meaning of a compiled rule.

### Replay Publication Changes In One Hub Window

The [saved-file test](../crates/leserpent-cli/tests/live_evidence/publication.rs)
only needs a Unix desktop, the CLI, the desktop app, and the two local
helpers. No running daemon, credentials or network are needed. Build the
executables as in [session comparison](#leserpent-session-comparison)
and set `LESERPENT_AVALONIA_PATH` to the desktop executable. To run this
test alone:

```sh
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --ignored --exact publication::saved_publications_replacing_one_file_match_the_cli_in_one_window
```

The driver opens `--verify-saved-evidence-pair A B` once **per group**.
It replaces B with [six original statuses](../project/status/evidence/gewyvern_publication_20261229.json)
and [eight more per installed package](../project/status/evidence/gewyvern_publication_installed_20261230.json).
The shipped window accepts 16 commands including close. Each package keeps
six main cases together, then uses a separate window for the two nonempty
handoffs. Each group starts with the original pair, reads each status
plain and reviewed, removes B and restores the original pair. After each change
the same selectors and window must show the current comparison. The driver
compares the window's structured report with CLI JSON, normalizing only
omitted optional fields. Separately the probe checks key controls including
the summary, source status, run, displayed counters, timeline and review
feedback. It does not establish that every control was legible or that a
person understood the result. A verified read can still have CLI exit 3.
This is a fresh read on demand, not a file watcher, a session identity
check or automatic resumption.

To compare a new [installed Linux trial](live-udp-capture.md#installed-publisher-replay)
before redaction, set `LESERPENT_PUBLICATION_REPLAY` to the absolute
parent of `sustained/`, `forced_ring/` and `pipeline/` for **one** build.
Use the same variable with the window command above or the CLI-only check:

```sh
cargo test --locked --profile lean -p leserpent-cli --test saved_evidence -- --exact publication::final_accounting_is_not_success_or_a_timeline
```

The variable is for these test drivers only. It adds eight terminal snapshots
to the normal fixtures. The driver checks the three product receipts agree
and reads the original summaries, including the failed publication followed
immediately by the new run on the same scope and port. No verdict file,
trace payload or running Linux service is needed. Do not substitute the
producer's exit code for the reader's: even a clean restart has no span
in a status-only comparison. Unset the variable for normal regressions.

For an installed pair, set `LESERPENT_AVALONIA_PATH` to the executable
through the [installed launcher](script-entrypoints.md#i-want-to-package-the-leserpent-macos-app)
and `LESERPENT_PUBLICATION_CLI` to the absolute installed `leserpent`
executable. Run only the exact window test above. It removes the two daemon
overrides; the app must have its own `leserpentd` and both products must
have their own `leserpent-lese`. To exercise a **separate** installation
built without either evaluator, also set
`LESERPENT_PUBLICATION_NO_EVALUATOR=1`. The driver checks actual absence
before expecting an unavailable review and CLI exit 2. A normal comparison
must still work. Do not remove helpers from a signed app or a user's install.

For the optional evaluator check, use an **unbundled** desktop build with
no adjacent `leserpent-lese`, and a directory containing `leserpentd` and
`leserpent-lese` for the test inputs. Use the same command with the filter
`publication::absent_evaluator_preserves_results_and_restoring_it_recovers_in_place`.
The test works only on temporary copies of the helpers. It checks an
ordinary comparison, review without the evaluator, successful review
after restoring it, absence again and a final ordinary comparison. The
original comparison must survive each failed review without a stale
success. Then restart with the same private review, edit the cutoff
before rereading and attempt to continue without the evaluator. The
interval stays supported and the new gap stays pending. Restore the
helper and restart again: only that gap should be checked. This test
is separate from the packaged checks, which include the evaluator.
The saved-file pipe supports `u` (compare and require the unavailable
message) in addition to the [fixed comparison and progress triggers](#leserpent-session-comparison).
It cannot supply new paths, scripts or planning requests.

### Leserpent Session Comparison

On Unix, run the [authenticated read tests](../crates/leserpent-cli/tests/live_evidence.rs)
with local loopback and private sockets enabled. The normal test suite uses
synthetic publishers and in-process daemon transports:

```sh
cargo test --locked --profile lean -p leserpent-cli --test live_evidence
```

The [private test directory](../crates/leserpent-cli/tests/support/private_dir.rs)
uses a fixed-width name under the OS temporary directory first, so later
allocations have the same path budget. If the complete socket pathname
would exceed the daemon's 100-byte limit, the IPC fixtures try Cargo's
test temporary directory instead. If both are too long, choose a shorter
`TMPDIR` or `CARGO_TARGET_DIR` for the run. This changes no product limits
and does not relocate ordinary saved-file tests.

To include the actual processes, build the Avalonia app for the current host
and set `LESERPENT_AVALONIA_PATH` to its absolute executable path (not a DLL
or an app directory). With a graphical desktop session, run from the workspace
root using the default target directory:

```sh
cargo build --locked --profile lean -p leserpentd -p leserpent-cli
cargo build --locked --profile lean --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --include-ignored --test-threads=1
```

The desktop tests use temporary databases, self-signed loopback endpoints
and synthetic publishers. One interrupts an outstanding read. Another
checks an unresponsive publisher and keeps the [same Hub window](../apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.PairProbe.cs)
open across a peer crash and restart on the same address, database, socket
and certificate. It waits for the actual owner lease (up to 30 seconds).
The [test driver](../crates/leserpent-cli/tests/live_evidence/pair.rs)
checks the rendered rows and compares the full typed projection with CLI
JSON, normalizing only omitted optional binding and rule fields for those
unclocked inputs. A [clocked case](../crates/leserpent-cli/tests/live_evidence/timeline.rs)
checks each client's estimated range against a known offset, compares
the remaining projection, then disconnects the peer and checks that the
Hub clears the old range and ticks. No existing
credentials, real collector, Team login or export files are needed.
On Linux the authorized-read test supplies a nonexistent `XDG_DATA_HOME`
and expects the read-only Hub not to create it. Do not prepopulate that
path to make a fresh-profile failure disappear.

The clocked case also requests the [timeline Harness](../apps/leserpent-lese/README.md#timeline-harness)
on the same view before and after disconnect. The desktop test pipe
accepts fixed triggers only: `r` reads the selected pair, `v` reads the
pair once via **Compare and verify** without a second fetch, `p` runs the
in-memory proposal probe on a fresh comparison and `q` closes the window.
`w` reads the current checklist; `c` runs **Continue checks** only on
an already displayed comparison. Neither fetches another pair. The
clocked fixture retains the checked interval and offers just the new
clock estimate. A separate explicit full card offers both. Disconnecting
B leaves just its gap checkable. The fixed takeover probes use `t` to hold
a valid receipt until **Take over** has retired it, `g` to set the saved
fixture cutoff to `1797163200136` and `b` for **Hand back and continue**.
Only the last action reads the pair again. No provider, source code or model input
is accepted on this pipe. A window accepts at most 16 triggers.
The test compares the CLI and Hub receipts separately from the time
estimates and checks both publishers' request counts. For the offline
desktop check, pass the rule argument so the evaluator is present:

```sh
"$LESERPENT_AVALONIA_PATH" --verify-saved-evidence-window docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json docs/examples/dns-overlap.lese
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --ignored --exact publication::handoff_rechecks_the_new_selection_without_reusing_approval
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --ignored --exact publication::continuation_uses_current_evidence_not_same_path_run_or_duration
cargo test --locked --profile lean --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target --test hub harness::
```

Run one foreground window suite at a time, including across builds.
The hand-back layout check needs the review to stay active until feedback
appears. Switching windows deliberately cancels automatic scrolling. This
is separate from the shared-profile tests, which open their own competing
windows and processes.

The first command also needs the helper path as above. The second drives
the same window with both source records and checks its output. It requires
a desktop build from 2.9.8 or later. The probe exercises
real controls, cancellation, altered text, a stale receipt and simulated
evaluator absence. An ordinary repeat must clear the result and its
accessible name.

For the 2.9.9 [takeover cases](../crates/leserpent-cli/tests/live_evidence/takeover.rs),
use a desktop from this checkout. Include **both** source records to run
the window's takeover, planner, restart and layout checks. The Rust
filter below runs the separate file, restart and loopback cases. They
use isolated profiles, a memory-only proposal provider where needed,
and no external account.

```sh
LESERPENTD_PATH="$PWD/target/lean/leserpentd" "$LESERPENT_AVALONIA_PATH" --verify-saved-evidence-window docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json docs/examples/dns-binding-a.json docs/examples/dns-binding-b.json docs/examples/dns-overlap.lese
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --ignored takeover --test-threads=1
```

The [desktop Lese session](../apps/leserpent-lese/README.md#saved-review)
has a separate offline window test. Place the matching `leserpent-lese` and
`leserpentd` executables beside the desktop, then run from the repo root:

```sh
"$LESERPENT_AVALONIA_PATH" --verify-desktop-lese --review "$PWD/docs/examples"
```

Check the final `desktop lese coverage valid:` line, not just the earlier
53-action baseline. Expect 83 distinct IDs: 77 applied, five requested
(two refresh and three synthetic account operations) and one key dialog
opened and cancelled. Compare `ids` to the desktop rows in
`gewyvern_status lese --json`. These are not 83 completed external effects.
The repeatable test supplies picker replies, including a cancellation and a late selection.
For `desktop protocol review valid:`, expect `saved=true` and
`recomputed=0` without a sibling `gewyvern`, or `recomputed=14` with the
matching reader. Both runs check the missing-host message via a simulated
failure, stale-result drainage and the five secondary count units. The
reader-equipped run also distinguishes a count mismatch from evidence gaps.
The `--review` run also uses a disposable local progress store. Look for
`Desktop checkpoints:` after a second window blocks access, a conflicting
close preserves the current draft and a new window restores only selections.
The extended pass opens five new reviews from a separate synthetic Hub.
It changes selectors without reading any daemon, holds actual local replies
across cancellation and a transient window, checks an exact preview against
one row, then saves, reopens, restores, forgets and reopens again. It also
contrasts a matching source selection with a missing one. Expect
`source_reads=0`, `source_restore=matched+missing`, `transient_cover=true`, `checkpoint=forgotten`,
`provider=memory`, `wizard_open=5` and `unexpected=0`. The desktop-only
navigation pass does not submit those forms.

The same `--review` invocation exercises the separate
[product profile](leserpent-product-lese.md). Its [101 ordered steps](../project/status/evidence/leserpent_product_lese_20270101.json)
are separate from the desktop trace: 67 product, nine guard and 25 form steps.
Check `desktop product valid:` for 13 actions, `desktop instance layout valid:`
for 64 focused button checks, 32 action rows and `sample_identity=true`,
and both `desktop instance valid:` and `desktop instance guard valid:`
for the two receipt/snapshot orders and an unrelated response. The windows
are real; the data, choices, submissions and acknowledgements are synthetic.
Only the dedicated `desktop form valid:` pass exercises the four lifecycle
forms with fixture callbacks. Expect four initial acknowledgements,
`superseded=1`, `unknown=1`, `auto_submit=0` and `network=false`.

Check the actual executable you launched. In the [January 1 run](../project/status/evidence/leserpent_desktop_coverage_20270101.json),
an older binary also reported 83 IDs but lacked the two source-restore cases.
The current extended review pass has 114 steps: a missing selection fails
with `requires_session`, a matching selection restores, and reading connected
data is still disabled. When copying sources with preserved timestamps into
a build tree, use fresh .NET outputs if the old binaries may look newer.

For a separate pass with actual system pickers, use
`--verify-desktop-lese --stdio` and follow the saved review example. Neither
mode exercises installed-app startup or a live service.

To check the actual standard-I/O channel without opening a picker, export
`LESERPENT_AVALONIA_PATH` as the full executable path, then run:

```sh
cargo test --locked --profile lean -p gewyvern --test gui_function_chain_tdd -- --ignored --exact desktop_channel::desktop_stdio_isolated_review --nocapture
cargo test --locked --profile lean -p gewyvern --test gui_function_chain_tdd -- --ignored --exact desktop_channel::desktop_stdio_isolated_product --nocapture
```

Both opt-in tests launch only `--verify-desktop-lese --stdio`. The first
checks 27 review receipts including disabled controls and rejected
`start_only` combinations. The second checks 28 product receipts including
stale instance handles, read-only previews and result boundaries. EOF must exit the
disposable desktop. It must not be interpreted as closing a normal Hub.
The matching `leserpent-lese --desktop-catalog` and `gewyvern_status lese --json`
must agree on desktop IDs, calls, parameter names and types, and the ten
`requires_human_confirmation` flags.

The [restart tests](../crates/leserpent-cli/tests/live_evidence/restart.rs)
open separate desktop processes on an isolated temporary profile. To
run just the offline group with the same build and environment as above:

```sh
LESERPENTD_PATH="$PWD/target/lean/leserpentd" cargo test --locked --profile lean -p leserpent-cli --test live_evidence -- --ignored restart:: --test-threads=1
```

For an upgrade comparison, set `LESERPENT_PREVIOUS_AVALONIA_PATH` to a
different desktop executable with its own `leserpentd` and `leserpent-lese`
beside it. Only `hand_back_after_reopen_retains_only_unchanged_evidence`
uses it, and only to seed private profiles. The seed process does not
inherit the current daemon path. The current desktop restores
with reversed defaults, takes over and hands back with either unchanged
input or a replacement at the same path. Without the extra path this checks
same-build restarts only. Record both executable identities before claiming
a cross-build result; this is not an installer test.

The first-save case sends both **Remember** clicks before reading either
reply. Both windows compared the same files; only one verified the result.
The driver accepts either winner, kills the acknowledged writer and checks
that only its work survives. Other cases hold the writer at a known point
to test both sides of a replacement or removal.

Only the redirected pair probes accept `LESERPENT_VERIFY_REVIEW_DIR`.
The driver supplies its own temporary directory, never the normal profile.
Additional fixed triggers inspect, remember, restore or forget the record
(`i`, `s`, `l`, `f`), continue directly from restored choices (`n`),
hold an uncommitted reply before the process is killed (`h`), make fixture
edits (`d`, `e`, `x`) or try to close after a conflict (`j`) or busy writer (`J`).
In the saved-file tests, `k` and `m` stop the writer before and after
replacing the record. `F` and `D` stop it before and after removing the
record. The harness terminates only its disposable child at each boundary,
then checks the committed selection in a fresh process. This exercises
process termination, not power loss. `Q` exercises the Quit handler with a
second request and a transient window; `C` makes two reviews compete on
Quit. A test listener vetoes any final shutdown request so the verifier can
check the result before normal exit. The five-file window probe additionally
reports `Shared review:` for windows inside one process. A conflict discovered
before or during close must remain visible even on the protocol page
(`protocol_close_conflicts=2`), with its report inputs and receipt intact.
No trigger takes a path, program, record or credential over the pipe.
The [session case](../crates/leserpent-cli/tests/live_evidence/restart_live.rs)
counts publisher requests separately at restore, reread and local check.
Neither a matching label nor a process restart establishes identity.
The five-file window probe also checks bound selectors, a changed
rule outcome and an unapproved proposal across three windows. The three-file smoke
command omits the two records.

Look for `Saved reselection: held_valid_read=true`. A real local read
finishes and its receipt is verified before the probe activates **Clear B**.
The probe releases that reply either while B is missing or after it
reselects the same file through the selection handler. Both cases must
keep A and the rule, reject a second review while the first is pending,
discard the old reply, and allow a new review of the current comparison.
The missing side must still be a gap even after a verified read. This
does not exercise the OS picker, physical input or unattended resumption.

**Window handoff.** Look for `Saved handoff:` and
`Saved handoff layout: samples=32 width=420`. The window cancels the
combined action, retires a completed comparison before its delivery,
and rejects a simulated late failure after a cutoff edit. It also replaces
the display while a verified reply to **Compare and verify** is withheld.
The next verification cannot start until that reply drains. The previous
summary must have exactly one timeline, no proposed program or approval,
and no second set of counters when B is missing. A new read folds an
expanded summary (`collapsed=true`). Clearing history must not change
the current view. With `simulated_picker=true`, cancelling the chooser
keeps the display, and neither a delayed choice nor a delayed error
supersedes a newer edit. This tests the window handler, not a native
file dialog. The layout pass uses eight built-in locales and
four text scales (100, 125, 150 and 200%) on the handoff controls and
summary, not a claim about the entire desktop or assistive technologies.

With both records and the rule, expect `Saved continuation:` and
`Saved continuation ownership:`. The [window probe](../apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.ContinuationProbe.cs)
changes the cutoff, checks the reduced proposal, then cancels during
the second gap. A stale receipt must leave that gap pending. A replacement
with equal values cannot accept an older visit. Clearing history retires
a scoped offer but must not interrupt a check independent of history.
The third command changes only the scope at the same path, then removes
B twice. Neither an identical duration nor a repeated missing-source
label permits carrying over a check.

The window-only checklist v1 contains `unchanged_sources` (A/B),
`still_supported`, `checked_now`, `pending` and `no_longer_checkable`
(row identifiers). The middle three partition the current checkable
rows; the last names previous targets that cannot be checked now.
This describes work, not a reusable request, grant or receipt.
The [same-name probe](../crates/leserpent-cli/tests/live_evidence/same_name.rs)
also changes B's publication generation between Hub reads. Only the CLI
observes the intermediate mismatch. The window has to notice the new
binding even though the interval and run ID are unchanged, including when
the original generation returns. The local row check must not fetch
either publication again.

With a rule the same command exercises the [single-row planner](../apps/leserpent-lese/README.md#single-row-proposals).
Expect `Timeline planner: transport=memory`: the HTTP handler is in memory,
but card discovery, source checks, approval, Lese execution and readback
use the desktop controls and local executable. No API key is loaded and
no billable call is made. Check both the recorded row and a missing B,
a declined or mismatched proposal, cancellation during generation and a
late execution receipt. The last command replays the recorded anonymous
timelines and checks each available row separately. None is a live
provider, installed-package or independent-host check.

For a macOS bundle, set `APP` to the path of the local `Leserpent.app`.
From the repository root, check the bundled executables instead of a
development helper. This probe uses a simulated planner and credential
store, not the paid provider:

```sh
codesign --verify --deep --strict "$APP"
env -u OPENAI_API_KEY -u LESERPENTD_PATH -u LESERPENT_DAEMON_PATH \
  "$APP/Contents/MacOS/Leserpent.Avalonia" --verify-saved-evidence-window \
  docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json \
  docs/examples/dns-binding-a.json docs/examples/dns-binding-b.json \
  docs/examples/dns-overlap.lese
```

Changing the displayed card must not call the provider. Changing the
preview source or target must not dispatch a read, even if a later
receipt check would have failed. For manual review, use
`--compare-saved docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json`
instead; **Ask OpenAI once** in that window is a real, billable action.

For real collectors, keep the two endpoints and trust roots separate. Use
the [connected comparison](../LESERPENT.md#compare-connected-captures)
with the same registered ID on both sides. Record each collector's
publication before and after the CLI and Hub reads. Compare exact fields
only when that side's generation stayed fixed across both clients. If a
window changed between clients, take a new sample, not a merged report.
Within a single read, mixed generations must instead fail closed. Check
both a transport outage and a process restart: these have different
identity expectations. A clean terminal checkpoint is checked at the
collector, not inferred from an unreachable endpoint.

The [Ubuntu and Cloud check](leserpent-2-roadmap.md#ubuntu-and-codex-cloud)
uses the bare ID `dns` in the Hub probe and `dns@1 dns@1` in the CLI.
For each stable pair compare the raw timeline exactly. Replay the estimated
relationship against **each reader's own** clock bounds. When swapping
the two sources, a physical control interval `[lo, hi]` becomes
`[-hi, -lo]`. Do not transfer the first client's estimate to the next
read. The clock control is independent evidence, not an input to the Hub.

To reproduce the same-name collision without the two machines, run
`cargo test --locked --profile lean -p leserpent-cli --test live_evidence same_name`.
This synthetic IPC test deliberately gives both publishers identical
run IDs and initial generation labels, then changes one during the read.
The opt-in desktop suite above also checks HTTPS in both directions.

For the [timeline check](leserpent-2-roadmap.md#clock-trial), use two
isolated guests with UTC, then start one guest's RTC behind and repeat
with the roles reversed. Do not change the host clock. Independently
bracket eight serial clock reads per guest with local monotonic time,
intersect the resulting per-guest estimates and subtract A from B.
Repeat after the trial. The configured RTC difference is not ground truth.
Use overlapping marker pairs, then delay one pair by the measured offset
to create a raw overlap without concurrent intervals. Repeat with single
markers, an empty window, a disconnected publisher, absent/restored clock
samples and an incomplete capture. Compare each client's own uncertainty
to the independent reference, not just to the other client's midpoint.
That first trial used synthetic publishers. To reproduce the subsequent
[live collector trial](leserpent-2-roadmap.md#live-collector-timeline), use
the two-guest setup below with these changes:

1. Use `--protocol dns --entry udp --capture-window-ms 14500 --capture-ring-kib 256`
   and a 128-fact limit on each collector. Start B's guest RTC at −8 s,
   +8 s or UTC. Use local request/reply traffic only. Bracket wall time
   and independent collector health readings before and after each pair.
2. For overlap, issue two bursts per side roughly 2.6 s apart. For
   staggered spans, start on fresh generations, space each side's two
   bursts by about 1.85 s and delay the lagging side by the measured skew.
   With UTC use a 4.5 s delay on B. For narrow spans use one exchange per
   guest. Inspect both reported and estimated relations.
3. Deliberately place B's bursts just **after** rollover. Read the closed
   window and its successor. Compare the change in cumulative retained
   count with B's next window, not the window still being served. Exercise
   empty windows on both sides, then stop only B's collector.
4. Restart B with `--capture-max-facts 4`. Send five exchanges, then
   one in the next window. Check that the 16 discarded observations
   remain visible, even in the window that fits. Check B's final accounting
   and exit 3. Restore 128 and require a new run under the same authority.
   Stop cleanly and check exit 0. These collector exits are separate from
   the client's exit 3 while observing running sources.

For the [Harness trial](leserpent-2-roadmap.md#harness-readback-trial),
add `--lese-harness timeline` to the CLI and use `v` in the same Hub
window for each of the 11 pairs per guest configuration. Require both
clients to report one observation in two effects with `status=verified`,
including missing or incomplete views. Match the public receipts; do not
compare private visit IDs or require identical clock bounds. Immediately
after the first pair use `r` before the publications change. The matching
plain view must have no receipt. Count that control separately.

Replay the [synthetic publications](../project/status/evidence/leserpent_timeline_pair_20261227.json)
and [collector readings](../project/status/evidence/leserpent_collector_timeline_20261227.json)
without a VM, daemon, network or desktop:

```sh
cargo test --locked --profile lean -p leserpent-protocol --lib saved_evidence::tests::clock_replay
cargo test --locked --profile lean -p leserpent-protocol --lib saved_evidence::tests::collector_replay
```

To repeat the [two-guest trial](leserpent-2-roadmap.md#two-guest-recovery-check)
on independently provisioned hosts:

1. Use each host's own [UDP service](live-udp-capture.md#window-limits)
   with a 15,000 ms window, 256-fact limit and 128 KiB ring. Omit
   `--protocol` to use the default UDP debug template. Register each
   local API as `dns` with a different daemon. The name is deliberately
   identical; this tests provenance, not DNS decoding.
2. Use two distinct authenticated loopback HTTPS endpoints, e.g. private
   forwards. For the optional window probe, supply the test tokens in
   `LESERPENT_VERIFY_CAPTURE_TOKEN` and `LESERPENT_VERIFY_PEER_TOKEN`
   (never arguments). Start the built desktop executable with
   `--verify-live-evidence-pair URL_A CA_A URL_B CA_B dns` and redirected
   stdin. After `pair:ready`, send one ASCII `r` byte per comparison and
   read a `pair:` JSON line. Send `q` to finish. The probe accepts up to
   16 reads, waits up to 60 s per trigger and does not control either host.
3. After attachment create a UDP client and server **inside each test
   cgroup**. Use guest loopback ports 31501 and 31502 respectively, three
   request/reply pairs on A and five on B. Wait for nonempty windows. Use
   the same two authorized endpoints for the CLI, with its own token
   variables as described in the [operator guide](../LESERPENT.md#compare-connected-captures).
4. Vary only the test forward, daemon or collector at a time. Keep the
   database, certificates, ports and registration fixed. After an unclean
   stop preserve the lease and wait out its remaining time. For the
   mixed-window case, shorten B's window to 10 ms: if a read happens to
   stay within a generation it is valid, not proof of rejection. Require
   an actual `generation_mismatch` from both clients before claiming it.

## TDD Workflow

This project should be worked in a test-driven way by default.

Every change should follow this order:

1. write a failing test for the new behavior or regression
2. implement the minimum code needed to make it pass
3. refactor only after the test is green

In practice, that means:

1. if the change is behavioral, start in `tests/runtime_tdd.rs`
2. if the change is a local invariant, start next to the source module
3. keep `cargo tdd` green before expanding scope

## Test Layout

### Rule tests

Rule-level behavior is specified in dedicated TDD files:

- `tests/template_rules_tdd.rs`
- `tests/fragment_rules_tdd.rs`

These tests protect invariants such as:

- template completeness
- program-model completeness
- hookpoint conflict rejection
- required fact coverage

### Scenario tests

Behavioral runtime scenarios live in the main acceptance spec:

- `tests/runtime_tdd.rs`

Rule-level invariants live in dedicated rule specs:

- `tests/template_rules_tdd.rs`
- `tests/fragment_rules_tdd.rs`

Shared fixtures live in:

- `tests/support/mod.rs`

These tests describe the current T1 acceptance behaviors:

- export contains `attach_plan`
- export contains `fragment_inventory`
- missing SYN-ACK remains replay-stable
- route fingerprint change rotates into a new flow
- facts beyond freeze cutoff are excluded from export and replay
- attach outcomes gate fact ingest
- rejected facts are exported and replay-stable
- UDP and process-aware program flows remain deterministic

### Environment-specific tests

Some tests are intentionally environment-specific:

- `tests/linux_smoke_tdd.rs`
  Linux-only real probe smoke/probe specs
- `tests/socket_input_tdd.rs`
  Unix socket ingest roundtrip spec
- `tests/tcp_socket_input_tdd.rs`
  TCP socket ingest roundtrip spec

In restricted environments, socket live tests may remain `ignored` because
local bind permissions are unavailable.

## How To Extend The Runtime

### Add a new fragment

1. add a new `FragmentDescriptor` to `builtin_registry()`
2. add or extend a failing scenario in `tests/runtime_tdd.rs`
3. add rule tests for conflicts and coverage if needed
4. only then update runtime behavior

### Add or change a program-flow rule

1. add a scenario test in `tests/runtime_tdd.rs`
2. update the template's `program_model`
3. only then update lower-level runtime code if the rule engine is missing a capability
4. verify export/replay stability for `program_flows`

### Add a future DSL compile target feature

1. treat `TemplateBinding` as the compile target
2. keep changes in the space of fragment selection, parameter binding, and runtime policy
3. do not introduce direct DSL-to-bytecode generation paths
4. verify the resulting binding still works through `SessionConfig`

### Add a new reason rule

1. add a scenario test in `tests/runtime_tdd.rs`
2. extend `ReasonProfile` or the reason builder
3. verify replay still recomputes the same result

### Change export format

1. add a test that covers the new export field
2. update `ExportBundle::to_json`
3. update `ExportBundle::from_json`
4. confirm replay remains deterministic

### Document the change

After behavior changes, update the matching document:

- fragment semantics -> `docs/fragments.md`
- export semantics -> `docs/export-format.md`
- runtime pipeline details -> `docs/architecture.md`
- `src/` layering and ownership -> `docs/module-boundaries.md`
- system boundaries or layering -> `docs/system.md`
- workflow changes -> `docs/development.md`
- project-facing capabilities -> `README.md`

## Practical Rule

If a code change does not come with a new or updated test, it is probably too
implicit for this project.

## Default Commands

The compact command shelf now lives in:

- [CLI recipes](cli-recipes.md)

The default contributor commands remain:

- `cargo tdd`: run the acceptance behavior suite first
- `cargo tdd-one <name>`: iterate on one named acceptance test
- `cargo tdd-rules`: run rule/invariant specs
- `cargo dev cache`: preview compiler caches without selecting built programs
- `bash scripts/perf/trim_workspace_disk.sh --dry-run`: preview rebuildable disk usage
- `bash scripts/perf/trim_workspace_disk.sh --apply`: reclaim local workspace disk from rebuildable outputs after previewing
- `cargo test --workspace`: run the full suite before finishing

## Workspace Hygiene

Use the [repository map](monorepo-stack.md) to identify source owners before
removing or relocating files. Disk size is not a measure of architectural debt:
a large build directory is not a reason to delete tested source modules.

| Location | Retention |
| --- | --- |
| `target/debug/`, `target/lean/` | Rebuildable profiles; preview and trim only when local builds/tests are idle |
| `target/release/` top-level files, `target/dev-workflow/*/publish/`, `artifacts/` | Retain current packaging/release outputs until replacement is verified |
| Cargo release/playground intermediates | Opt in with `cargo dev cache --include-release` |
| Managed `dotnet-artifacts/{bin,obj}` | Only the broader trim script with `--include-intermediates` selects these |
| `target/package/`, `target/validation/`, `docs/fixtures/` | Inspect separately; package checkpoints and verification evidence are not ordinary compiler caches |
| exported source directories and `export-manifest.json` | Retain when referenced by a proof; inspect temporary paths as carefully as repository-local paths |
| app-local `bin/`, `obj/`, `node_modules/`, Python caches | Rebuildable only when ignored, untracked and unused; do not follow symlinks |
| shared Cargo/NuGet caches and SDK/workload packs | Reusable toolchain inputs; not a checkout-local cleanup target |
| runtime databases, profiles, credentials, installed apps, `.git/` | User state and Git history; never build-cache cleanup |

Start with `du -h -d 1 .` and `du -h -d 2 target`, then preview the trim below.
`target/lean/deps/` can still accumulate large test binaries and feature/profile
variants even though `lean` disables incremental compilation. Do not delete
individual hashed dependencies or fingerprints by age; reset build metadata
and its matching outputs together. A small or empty
`incremental/` does not mean the whole profile is small: linked test executables
can dominate `deps/` after repeated feature combinations and source revisions.

### Retain Built Programs

Finish validation and stop builds and programs using these outputs first.
The native command previews by default. Review the list before applying it:

```sh
cargo dev cache --dry-run
cargo dev cache --apply
```

Only `.fingerprint/`, `build/`, `deps/` and `incremental/` under `debug/` and
`lean/` are selected. Add `--include-release` to **both** commands to include
`release/` and `playground/`. The only roots are this checkout's `target/`,
`target/wasm32-unknown-unknown/` and `target/aarch64-unknown-none/`. A custom
Cargo target directory does not redirect cleanup. Top-level executables,
examples, published apps, managed outputs, packages and validation records
stay in place. Retaining a binary does not establish that it is up to date.

The tool checks the Cargo cache marker, Git ignore/tracking state, physical
directories, nested worktrees and profile locks before removing anything.
An I/O failure during removal is not rolled back. The preview counts logical
bytes, including hard links; compare `du -sk target` before and after instead
of treating this as free space. The next build or test will recompile.
To recheck without Cargo rebuilding the tool, run the already built
`./target/lean/gewyvern-dev cache --dry-run` with the same profile selection.

### Reset Whole Development Profiles

The broader script also removes development tools built in the selected
profiles. Invoke their normal Cargo entrypoint to rebuild them when needed.

Build outputs and test sources have different retention rules. Rust `target/`,
.NET `bin/`, `obj/`, and `TestResults/`, frontend `node_modules/`, Python bytecode
and caches, and generated `artifacts/` bundles can be recreated. Remove them
only when no build, validation, or application is using those paths. The trim
script defaults to preview-only and requires `--apply` to remove ignored,
untracked cache directories and the local Cargo `dev`/`lean` profile outputs.
It explicitly selects this checkout's `target/`, regardless of
`CARGO_TARGET_DIR`, and refuses symlinked Cargo outputs. Release outputs,
`target/package/`, `target/validation/`, shared dependency caches, and installed
applications are retained. Separately inspect release bundles under
`artifacts/` before removing them. Do not follow output symlinks into another
workspace or remove a caller-supplied shared Cargo target cache implicitly.

For a deeper reset, close applications using build outputs and stop all
builds. Use the same flags for the preview and the actual trim:

```bash
bash scripts/perf/trim_workspace_disk.sh --dry-run --include-intermediates
bash scripts/perf/trim_workspace_disk.sh --apply --include-intermediates
```

This also resets `target/release/{.fingerprint,build,deps,incremental}` as
a set and `target/dev-workflow/{desktop,control}/dotnet-artifacts/{bin,obj}`.
It does not clean the whole release profile, examples, or published bundles.
The next release build will recompile dependencies; the next managed build
needs a restore. Do not use this option if you need to link against existing
intermediates or rebuild offline without the necessary dependency cache.

An unpacked Cargo package can contain its own nested `target/` cache. Inspect
that directory separately while builds are idle; it is not part of the source
checkpoint. If it is ignored, untracked and not symlinked, clean only its build
profile with an explicit `--target-dir`. Preserve the adjacent `.crate` archive,
unpacked source, manifests and proof records. Historical package versions do
not by themselves justify deleting evidence or old compatibility checkpoints.

When `target/debug/incremental/` dominates disk usage, removing only that
directory while no compiler is running preserves compiled dependencies,
executables, and `target/validation/` evidence. The next changed development
build recreates its incremental state. Use
`cargo clean --locked --offline --profile dev --target-dir ./target --dry-run`
from the repository root to preview a broader reset. Removing `--dry-run`
clears local debug build outputs while preserving release outputs and
validation evidence. Use `--profile lean` to reset only the lean outputs.
Prefer targeted test packages and targets during iteration, and reserve full
workspace test runs for integration and release checks.

.NET stores expanded NuGet packages in a shared user cache. Keep the package
directory shared across builds instead of adding per-run `NUGET_PACKAGES`
directories. The repository enables `updatePackageLastAccessTime` to help review
unused package versions, but up-to-date restores do not refresh those timestamps;
check active asset and lock graphs before pruning a version. Remove its
`.nupkg.metadata` completion marker first, then remove the whole version directory
while no restore or build uses it. The developer workflow will restore a missing
package on its next build. See
[NuGet cache management](https://learn.microsoft.com/en-us/nuget/consume-packages/managing-the-global-packages-and-cache-folders).

Use `dotnet workload clean` with the SDK installation that owns the workloads to
collect orphaned workload components. Installed Android workloads are toolchain
inputs; preserve their active packs instead of deleting individual files inside
them or clearing all NuGet packages after every build.

Remote `~/.cache/gewyvern/` target caches, mirrored workspaces, and completed
one-off proof workspaces are also disposable after checking active processes
and releasing workspace locks. Before deleting a proof workspace, check whether
retained evidence still references its logs, source export or manifest; its
location under a temporary directory does not make it unreferenced. Preserve
checked-in `docs/fixtures/` evidence,
runtime state, databases, credentials, installed applications, and Git history.
Pruning a cache means the next build may be cold; it does not retire a feature.

Old protocol and migration tests remain valid while their contracts are
supported. Consolidate duplicated test compilation rather than deleting that
coverage. Remove an implementation only after checking callers, native
replacements, release tooling, and status-tensor evidence paths together.

### Linux Qualification Storage

For protocol validation, keep source, build cache, and evidence as siblings
in a distinct run directory: `src/`, `target/`, and one report directory per
test invocation. From the source checkout:

```bash
: "${run_dir:?set run_dir to the absolute directory of this qualification}"
export CARGO_TARGET_DIR="$run_dir/target"
cargo protocol-qualify-build
```

Reuse the emitted binary for repeats; allocate a fresh **report directory**,
not a fresh compiler target, for each one. For a routine catalog check use
`cargo status-validate`; it uses the same low-disk profile. Neither alias
changes normal developer, CI, or release build defaults.

When all tests have exited, record the CLI hash and test outcome and verify
the saved reports. From that same checkout, preview
`cargo clean --locked --offline --profile lean --target-dir "$run_dir/target" --dry-run`,
then omit `--dry-run` to remove that build profile. For older runs built
under `debug/`, select `--profile dev` instead. Never clean the run directory
as a whole or apply this to another project's target. After an interruption,
check for live tests, collectors, and occupied cgroups before cleanup.

If the source included uncommitted changes, a commit ID alone cannot
reproduce it. For a finished, idle run, archive the **actual** source tree.
Use a fresh archive name; on Linux, compare with GNU tar
(`tar -dzf src.tar.gz src` from the run directory), record a SHA-256,
and only then remove the expanded copy. Keep raw reports, peer observations,
and release/package artifacts in place. To restore, verify the digest and
extract into a new directory. Do not purge the Docker builder or shared
Cargo/NuGet stores as part of a qualification cleanup.

## Linux Bring-Up

When work touches real eBPF probe/attach behavior, switch to the headless Linux
flow documented in `docs/headless-linux.md`.

Useful commands there:

- `cargo linux-smoke`
- `cargo tdd`
- `cargo test --workspace`

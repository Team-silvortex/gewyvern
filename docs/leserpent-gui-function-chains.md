# Leserpent GUI Function Chains

This document defines how Leserpent distinguishes renderer capability from a
user-reachable product feature. The authoritative inventory is
[`project/release/leserpent-gui-function-chain.json`](../project/release/leserpent-gui-function-chain.json).
Its Rust validator lives in `src/gui_function_chain.rs`.

## Lese Action Parity

The target is **100% of user operations**, not 100% of controls, screenshots or
test cases. A Lese program should be able to request the same outcome a user
can request, subject to the same checks, confirmation and result semantics.
Coverage never grants permission. For example, reading whether Refresh is
enabled is not requesting a refresh, and a successful click is not a receipt
for the underlying operation.

Run `cargo run --bin gewyvern_status -- lese --json` for the current
[action inventory](../project/status/leserpent-lese-operations.json).
These counts describe **source registrations as of January 1, 2027**, not
released features or passing tests. The 30 desktop additions (eight Hub,
three account and 19 review) and the 17 product additions are separate
inventories. The latter use the native desktop, not a browser.

| Scope | Mapped | What the count means |
| --- | ---: | --- |
| Product operation families | 26/26 (100.00%) | Eight domain operations, one presentation family and 17 native product bindings. All 26 operator rows count; nine internal rows do not. |
| Audited desktop actions | 83/83 (100.00%) | The opt-in [desktop session](../apps/leserpent-lese/README.md#desktop-actions) maps 19/19 Hub, 3/3 account, 46/46 review, 4/4 rule, 4/4 tutorial and 7/7 language actions. |
| GUI observations | 10, excluded | Five Hub fields, the timeline and four conditional timeline rows. These are read targets, not a grant to act. |

**Where the 17 calls go.** The [native product profile](leserpent-product-lese.md)
adds five reads and twelve requests that require a human decision. The Hub
owns the lifecycle forms. A connected window owns its fleet, and each
runtime card owns a native panel with its own target and feedback. Opening a
diagnostic work session and unregistering one instance are available on that
panel. They do not require a browser, a web login or a global active runtime.
The historical inventory ID `rust-web-console` identifies the shared session
handoff, not a requirement to embed the Web console. Nothing here promises
equivalent Lese coverage of browser controls.

**Local macOS arm64 verification, January 1.** The [native product receipts](../project/status/evidence/leserpent_product_lese_20270101.json)
record 101 steps for the 17 additions, separately from the desktop counts.
Thirteen operations returned a result on synthetic data and the four lifecycle
forms returned only an initial acknowledgement. All twelve decision paths
also exercised cancellation. The per-card checks used two instances with the
same display name and revision but different IDs. No live service was changed.

The earlier [desktop operation receipts](../project/status/evidence/leserpent_desktop_coverage_20270101.json)
cover all 83 audited actions, including the 30 additions. Distinct outcomes
were 77 `applied` (including five forms opened without submission), five
`requested` (refresh and simulated account actions), and one key dialog opened
then cancelled. The 46 review actions include that cancellation. The scripted
fixture handled approval and file selection, used a memory-only proposal and
never read a live source. This is not installed-app or service acceptance.

The managed and reader-equipped NativeAOT runs agreed on all 524 ordered
steps. The default NativeAOT bundle ran 459; the difference was confined to
the optional protocol reader. Both covered missing and matching checkpoint
sources without starting a connected read. See the [reproduction steps](development.md)
for how to check the loaded build, including the separate standard-I/O test.

**Earlier baseline: 53 bindings.** [Local macOS checks with LeseLang 0.5.2](../project/status/evidence/leserpent_protocol_review_20270101.json)
exercised all 53 then registered with scripted file choices. The NativeAOT bundle
with the optional reader recomputed 14 synthetic cases. The smaller bundle
could open a portable summary but correctly reported that recomputation
was unavailable. The [0.5.3 rerun](../project/status/evidence/leserpent_leselang_053_20270101.json)
covered the same 53 actions, including all eight protocol review calls.
The unmodified 2.10.0 source build exercised 45 actions. All 277 of its
action, status and window triples occurred in order in both new runs
(366 requests with the reader, 301 without). The additional actions came
from the host, not the language upgrade. These runs include observations,
cancellations and refusals; they used no live service or model.

**Earlier native checks.** The December 30 runs below used local builds,
not an installed 2.9.9 package. They predate the protocol review group.
The [January 1 checks](../project/status/evidence/leserpent_review_checkpoint_races_20270101.json)
compared shared review progress in the GUI and Lese before the 2.10.0 bump.
Reading checkpoint state does not add a mapped action.

The [first macOS run](../project/status/evidence/leserpent_desktop_lese_20261230.json)
covered the original 18 actions, including the system file picker and
cancellation. In the [two-card run](../project/status/evidence/leserpent_desktop_cards_20261230.json),
both the managed and NativeAOT arm64 builds exercised all 26 mapped
actions in three 105-request runs each. Each build also ran the same 28
requests over standard I/O, including the eight card actions and a manual
editor takeover. When another window blocks the Hub, remembered filter
focus is not a current focus claim. The windows and Lese VM were real;
settings, data feeds and download source were disposable fixtures.
Neither build establishes installed-app parity.

In the [saved review run](../project/status/evidence/leserpent_desktop_review_20261230.json),
each build repeated the same 181 requests twice, exercising all 45 bindings
in macOS windows with scripted file choices. A separate NativeAOT session
used the system picker and keyboard input. Its 40 requests covered all 19
review actions, including a refused scripted return after a keyboard edit.
After explicit return from the window, the 19 ms recorded overlap still held,
but A missed the new cutoff by 1 ms. Only that new gap needed checking.
The rule no longer passed. No live service or model was involved.
The separate narrow-window check passed 5/5 managed and 5/6 NativeAOT
runs. In one inactive window, the verification result stayed off screen.

**Current source inventory.** The 15 groups in `desktop_groups` are
subsets of `desktop_areas`, not additional operations.

| Group | Mapped | User outcomes |
| --- | ---: | --- |
| `tutorial` | 4/4 | Choose a step, go back, continue or finish, close. |
| `language` | 7/7 | Select preference and source, download, install, remove, apply, cancel. |
| `hub-navigation` | 4/4 | Open the tutorial, language settings or comparison, toggle advanced controls. |
| `hub-filter` | 3/3 | Focus, set and clear the local search. |
| `hub-card-navigation` | 4/4 | Open the card's rule editor, daemon session, saved connection settings or selected runtime workspace. |
| `hub-operations` | 8/8 | Open five manual forms, request refresh of the sole visible card or all cards, ask to close the Hub. |
| `account` | 3/3 | Ask to sign in, cancel sign-in or sign out, subject to the current account button. |
| `rule` | 4/4 | Edit a draft, run a read-only check, reset the example, close. |
| `review-conditions` | 10/10 | Pick or clear saved files, records and a rule, set the cutoff, toggle record checks, set a source label and revision. |
| `review-comparison` | 6/6 | Compare, compare and verify, verify the displayed answer, continue remaining rows, reveal reasons or the previous answer. |
| `review-handoff` | 3/3 | Pause, hand back and continue, or end without running. A real user intervention reserves release to the user. |
| `review-protocol` | 8/8 | [Select a mode](../apps/leserpent-lese/README.md#protocol-review), pick a report or clear its selection, set or clear four counts, request a diagnosis. |
| `review-source` | 3/3 | Switch source mode or select a daemon or instance by a one-reply, side-specific handle. Comparisons remain [saved-only](../apps/leserpent-lese/README.md#saved-review). |
| `review-progress` | 7/7 | [Cancel a comparison or check](../apps/leserpent-lese/README.md#saved-reads-and-cancellation), clear history, toggle the progress panel, ask to save, restore or forget a checkpoint. |
| `review-planner` | 9/9 | Toggle the [planner](../apps/leserpent-lese/README.md#saved-planner) or work details, prepare pending rows or a fresh card, draft, check, ask for key setup, generation or approval. |

**Ten `request_*` bindings require human confirmation**: Hub close, three
account actions, three checkpoint actions and three planner decisions.
The script cannot answer the prompt. Opening a wizard does not submit it;
`requested` is not a refresh or account result. A queued workspace is not
an open one. Observing a pending destination or visit is not an extra action.

The scopes overlap. Do not sum them or publish a whole-app percentage.
The desktop inventory does not enumerate every secondary dialog, remote
workspace or Web control. A and B, different cards, tutorial pages and
keyboard equivalents are parameters or shortcuts, not extra actions.
The independent saved-comparison `evidence.*` reads are not GUI controls.

In the original product profile the domain mappings are list, inspect, history,
bounded initial logs, refresh, capability refresh, confirmed deployment and
debugger cancellation. These include **5/5** current typed `UiAction`
variants, not five additional operations. The presentation family has one representative call
(`ui.activate`); its **62** vocabulary entries (10 mutations, 26 waits,
26 assertions) are checked separately against the renderer and samples.
They do not count as 62 product features. Neither exporting a script nor
clicking **Run check**, **Hand back** or **Continue** proves that a script
can initiate those actions.

For a new operation, record the user entry before claiming a binding.
An unmapped row has `binding: null`. A mapped row names its call, host
implementation and regression. `validate` checks the inventory and source
anchors, not whether the tests passed or an installed app completed a task.
The [regression suite](../tests/gui_function_chain_tdd.rs) also checks the
known event registration patterns. Review new windows, custom shortcuts
and semantic differences manually; the inventory is not a UI crawler.

## Closure Rule

A GUI feature is closed only when every stage declared by its function chain
has source-anchored production evidence:

1. `entry`: a user can reach the control from the shipped product.
2. `semantic`: the control resolves to a typed, frontend-neutral intent.
3. `transport`: the intent crosses the authenticated bounded transport.
4. `authority`: the intended Rust authority, or the declared 1.x compatibility
   authority, executes it.
5. `persistence`: durable mutations retain state, audit, or a receipt.
6. `projection`: the result returns through a bounded safe projection.
7. `feedback`: the operator sees a terminal or explicitly pending outcome.
8. `automation`: the same operation is available through canonical Leselang
   when equivalence is part of that chain.

Renderer fixtures cannot satisfy `entry`, transport mocks cannot satisfy
`authority`, and a successful request without authoritative projection cannot
satisfy `feedback`.

## Coverage States

| State | Score | Meaning |
| --- | ---: | --- |
| `closed` | 100 | Every required stage has production evidence. |
| `partial` | 50 | A production path exists, but at least one required stage or operation is missing. |
| `conformance-only` | 25 | Protocol, fixture, or renderer proof exists without a product path. |
| `absent` | 0 | No implementation exists on the required surface. |

Target and bridge surfaces are reported separately. A closed 1.x Web bridge is
valuable compatibility evidence, but it does not make the Rust-hosted 2.0 Web
surface complete.

## 2027-01-01 Source Matrix

| Surface | Lifecycle | Score | Closed | Partial | Conformance only | Absent |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Avalonia desktop | target | 100 | 10 | 0 | 0 | 0 |
| Rust-hosted Web | target | 100 | 1 | 0 | 0 | 0 |
| ASP.NET Web | bridge | 100 | 5 | 0 | 0 | 0 |

The combined target score is 100. The closed Avalonia families are fleet
observation, runtime control, existing-runtime registration, daemon lifecycle,
Gewyvern lifecycle, authority health, Rust-authoritative Orchestra control, and
the suspended Leselang debugger workflow, plus live product Leselang
presentation automation and per-instance diagnostic session handoff. The native
Orchestra workspace now closes revision-fenced plan discovery, automatic run,
queued-only cancellation, lineage-bound retry, authenticated history/event
drilldown, and idempotent cleanup. Guided plans stay visibly review-first. The
registration editor separately closes already-running runtime intake and
revision-fenced metadata updates: the daemon produces a side-effect-free plan,
field edits invalidate it, and an explicit confirmation applies the same command
identity without sending deployment credentials or service secrets. The
Rust-hosted console now maps plan discovery, run and event history, the fleet
board, execute, cancel, retry, and generic session handoff directly onto native
Rust authorities. The session aggregate is bounded, request-idempotent,
restart-recoverable, portable across export/import, and removed transactionally
with its owning runtime. This closes the last target GUI function-chain gap
without moving authority back into the ASP.NET bridge.

`leserpentd` now serves the exact packaged TypeScript console from its existing
authenticated HTTPS listener. Public HTML, JavaScript, CSS, branding, and
language-pack requests reject credential-bearing variants; API requests require
the daemon Bearer token and reject disagreeing legacy and Authorization values.
The first-screen capabilities, fleet summary, attention, runtime, session, and
safe cleanup-preview reads project live `ControlRuntime` state without endpoint
credentials. With explicit `--web-console-writer`, fleet status/capability
refresh enters the existing typed effect queue and single-runtime deletion uses
the durable revision-fenced unregistration transaction. Each daemon start uses
a fresh CSPRNG writer identity, and the resulting ticket stays inside
`leserpentd`; same-origin mutation intent is mandatory, and a later bridge writer
claim moves Rust Web to visible `409` standby. Cleanup previews now classify the
live failed, unobserved, and filtered-slice targets into canonical v2 plan tokens;
execution recomputes that plan, requires `CLEAR N` for a whole slice, commits at
most 128 revision-fenced targets atomically, and replays a durable receipt after
a lost response. The shared UI disables cleanup controls whenever the daemon
reports that this writer capability is unavailable. The adapter layer now
atomically creates, replaces, and removes native Keychain or Secret Service
items. Health, status, discovery, and deployment share an atomically replaceable
target catalog, so a committed target becomes visible to every adapter without
restart. Registration planning remains strict and secret-free. The writer-only
`/v1/runtimes/register` path now persists a schema-v21 intent before writing the
credential, applies an idempotent runtime command, hot-activates the target, and
then commits a durable binding. Exact retries replay the same operation, startup
recovers every pre-commit window, and copy-on-write secret aliases are drained by
durable garbage collection after rotation, conflict, or deletion. The coordinator
accepts root `http://127.0.0.1:PORT/` and `http://[::1]:PORT/` origins without a
CA. A remote Gewyvern target must instead use a root HTTPS origin without path,
query, or credentials and carry an explicitly reviewed PEM CA of at most 32 KiB.
The browser computes and displays its SHA-256 fingerprint before planning; the
secret-free v3 plan token binds that digest, and submission rejects PEM drift
before mutating runtime state, credentials, or bindings. Binding schema v2 keeps
the public CA and digest for exact restart recovery while legacy schema-v1
loopback bindings remain readable. Ambient platform PKI is never registration
authority. Real TLS tests prove accepted in-memory CA trust, wrong-CA rejection,
the browser-to-daemon boundary, and registration replay.

Persistence checkpoint and export no longer cross the bridge. Writer mode gates
`POST /v1/persistence/save`, which commits the runtime's checksum-bound snapshot
only after its journal is terminal and is restart-recovered by the same SQLite
authority. Capabilities derives `lastSavedAt` from the newest checksum-valid
snapshot instead of maintaining a second status cache. Authenticated
`GET /v1/persistence/export` emits the legacy-compatible
schema-1 control-plane document directly from live runtime projections, walks all
retained Orchestra runs through bounded validated pagination, rejects export while
registration recovery is pending, and never serializes target credentials or
internal secret handles. The response is a `no-store` attachment and remains under
the protocol response bound. The shared importer now accepts the backend's
advertised compatible schema range instead of incorrectly requiring exactly
schema 1. Writer-fenced `POST /v1/persistence/import` now strictly decodes that
portable schema, validates and imports bounded sessions, rejects unresolved
recovery metadata, non-terminal Orchestra runs, active effects, and incomplete
authority checkpoints, then atomically replaces the revision-rebased domain
snapshot, validated Orchestra history, and session aggregate. Two checksum-bound
copies define the new recovery epoch, runtime logs are cleared, and both static
catalog targets and dynamic credential bindings must retain their canonical
runtime/origin identity. Unit, restart, and real TLS tests cover success,
rollback, and conflict paths.

The same authenticated host now exposes strict dynamic Orchestra routes. Plan
responses adapt the Rust catalog to the shared camel-case UI contract; bounded
history/event readers and a 256-item fleet projection consume only validated
SQLite envelopes. Execute, cancel, and retry require daemon-owned writer mode,
retain command replay and plan-revision fences, and return `202 Accepted`. The
guided session plan uses the same writer fence and exposes its control only when
`orchestraSessionHandoffAvailable` is true. SQLite schema 22 persists the
request-idempotent session and its terminal handoff run, while strict list,
detail, create, and stop routes expose the bounded projection. Real TLS tests
prove create, replay, lookup, stop, and direct session creation over the shared
TypeScript contract. The Rust Web target is therefore closed.

The debugger workspace starts a bounded daemon-owned VM only to its first
effect, mounts the Rust-authored `UiDocument`, and routes its session-bound
cancel action through a strict .NET client. Cancellation is reviewed as a
side-effect-free dry-run, sealed to the issuing client and principal, before
explicit confirmation consumes the continuation and writes the VM audit. The
desktop New action stays fenced while that effect is waiting. Active-session
reconstruction after a daemon restart remains a VM-host resilience concern, not
part of this closed in-process observation-and-cancellation chain. Deadline
expiry still converges to a terminal revision and releases the 32-session
registry. Cancellation audit is restart-durable within a bounded 64-journal
retention horizon.

The debugger's **Run live** entry now starts that same Rust VM and receives only
the typed pending `PresentationOperation`; continuation state never crosses the
wire. Avalonia applies each atom to the current product window, reports a typed
applied or rejected outcome, and lets the Rust authority consume the continuation
and persist the re-entry result. The loop is capped at 64 effects, strict .NET
decoding binds effect ID, revision, node ID, and required capabilities, and an
adapter rejection converges to visible terminal failure instead of leaving a
suspended session. Wire, real TLS, strict-client, and native-control probes cover
the closed chain.

## Commands

Validate the status tensor and all GUI source anchors together:

```bash
cargo run --quiet --bin gewyvern_status -- validate
```

Inspect the GUI-only human or machine view:

```bash
cargo run --quiet --bin gewyvern_status -- gui
cargo run --quiet --bin gewyvern_status -- gui --json
```

Inspect Lese mappings and gaps separately:

```bash
cargo run --quiet --bin gewyvern_status -- lese
cargo run --quiet --bin gewyvern_status -- lese --json
```

Any new operator command, query, protocol request, product route, or GUI surface
must be added to the inventory and assigned to exactly one function chain. A
non-closed claim must retain an explicit gap; a closed claim must carry every
required stage anchor.

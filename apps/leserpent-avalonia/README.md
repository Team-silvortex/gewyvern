# Leserpent Avalonia Renderer

<p align="center">
  <img src="../../assets/branding/leserpent-icon.png" alt="Leserpent feathered serpent icon" width="220">
</p>

This directory is the replaceable .NET renderer line for the Rust
`leselang-ui` contract. It contains both the strict semantic renderer core and
the first Avalonia desktop control shell.

## Conformance

Rust generates the comprehensive version-1 fixture consumed by the standalone
renderer conformance executable:

```bash
cargo run --quiet -p leselang-ui \
  --example render_presentation_conformance_fixture -- \
  apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json
```

Build and execute the renderer conformance check:

```bash
dotnet build \
  apps/leserpent-avalonia/src/Leserpent.RendererConformance/Leserpent.RendererConformance.csproj

dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.RendererConformance/Leserpent.RendererConformance.csproj \
  --no-build -- \
  apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json
```

The renderer rejects payloads above 2 MiB, unknown JSON members, schema or
revision drift, malformed patch shapes, duplicate IDs, cyclic moves, invalid
localized text, unlabelled actions, and runtime-binding mismatches. It mounts
the previous document, applies every incremental operation, and compares its
semantic tree with the Rust-produced next document. The frozen primary fixture
`renderer-conformance-v1.json` remains the smaller version-1 semantic and native
control compatibility baseline.

The separate candidate fixture carries Rust-generated
`UiPresentationOperation::Activate`, `Focus`, `NavigateFocus`, `ScrollIntoView`, `AssertVisible`,
`AssertHidden`, `WaitHidden`, `AssertRealized`, `WaitRealized`, `WaitVisible`,
`AssertFocused`, `WaitFocused`, `AssertUnfocused`, and `WaitUnfocused`, plus `AssertEnabled`, `AssertDisabled`,
`WaitEnabled`, `WaitDisabled`, `OpenWindow`, `CloseWindow`, `AssertWindowOpen`, `WaitWindowOpen`,
`AssertWindowClosed`, `WaitWindowClosed`,
`AssertSelection`,
`WaitSelection`, `AssertChildCount`, `WaitChildCount`, `AssertText`,
`WaitText`,
`AssertAutomationId`,
`WaitAutomationId`,
`AssertNodeKind`,
`WaitNodeKind`,
`AssertActionKind`,
`WaitActionKind`,
`AssertActionLabel`,
`WaitActionLabel`,
`AssertActionAvailable`,
`WaitActionAvailable`,
`AssertActionUnavailableReason`,
`WaitActionUnavailableReason`,
`AssertFormField`,
`AssertFormFieldInputKind`,
`AssertFormFieldRequired`,
`AssertFormFieldMaxLength`,
`AssertFormFieldPlaceholder`,
`WaitFormField`,
`WaitFormFieldInputKind`,
`WaitFormFieldRequired`,
`WaitFormFieldMaxLength`,
`WaitFormFieldPlaceholder`,
`AssertAccessibleName`,
`WaitAccessibleName`,
`AssertAccessibleDescription`, and
`WaitAccessibleDescription` values. The same fixture carries
`UiAdapterManifest` payloads for a developer-owned Avalonia adapter and a
generated TypeScript/web binding; RendererCore decodes them with strict
source-generated JSON metadata, validates document/event/patch support, checks
the complete presentation atom/profile set, validates canonical family/effect
metadata, and rejects unknown manifest fields, numeric enum tokens, invalid
binding kinds, invalid presentation atoms, and invalid profiles.
RendererCore strictly round-trips all
62 and validates valid, missing, noninteractive,
selectionless, textless, and invalid-expected-text targets before the Avalonia shell proves
native action activation through exactly one `Button.ClickEvent`, with missing,
non-action, unrealized, hidden, and disabled targets rejected before callbacks,
plus native focus, typed native sequential focus navigation with stable destination
reporting for next and previous, stable visual-index boundary navigation for
first and last, all with no action activation,
bring-into-view, viewport-aware visibility,
native hidden-state assertion, dispatcher-yielding hidden wait with external
hidden transition and persistent visible timeout; the verification path
restores the surface on the normal UI queue and then crosses a dedicated Render
yield so visibility polling cannot starve relayout,
native realization,
fixed-deadline dispatcher-yielding realization wait, fixed-deadline
viewport-aware visibility wait without implicit scrolling, plus side-effect-free
focus, external focus waiting without implicit focus mutation, unfocused-state,
external unfocused waiting without implicit focus mutation, deactivation-aware
persistent-focus verification, enabled-state,
disabled-state, external enablement waiting, external disablement waiting with a
persistent enabled timeout, idempotent non-activating native window open/close,
native window-open visual-tree membership,
dispatcher-yielding window-open waiting,
native window-closed visual-tree detachment, dispatcher-yielding window-closed
waiting on a detached surface, persistent open-window timeout without invoking
native close,
native idempotent and reversible selected/unselected mutation with no action
activation or focus movement, native selected/unselected observation,
dispatcher-yielding selection wait, stable immediate-child cardinality without
realizing virtualized children, external-patch child-count waiting with a
persistent mismatch timeout, actual displayed-text,
dispatcher-yielding text wait with external text transition and persistent
text mismatch timeout, and
automation-id, dispatcher-yielding automation-id wait with an external native
property transition, persistent mismatch timeout, no focus transfer, and no
action activation, node-kind, dispatcher-yielding node-kind wait with persistent
mismatch timeout, action-kind, dispatcher-yielding action-kind wait with
persistent mismatch timeout, explicit action-label,
dispatcher-yielding action-label wait and persistent label mismatch timeout,
action-unavailable-reason,
action-availability, dispatcher-yielding action-availability wait and timeout,
action-unavailable-reason, dispatcher-yielding action-unavailable-reason wait and clearing,
form-field-label, form-field-input-kind, form-field-required-state,
form-field-max-length, form-field-placeholder,
dispatcher-yielding form-field-placeholder waiting with external placeholder
transition and persistent mismatch timeout, scoped schema-bound native form-value
mutation, exact form-value assertion, dispatcher-yielding external form-value
waiting, persistent mismatch timeout, scope disposal, and no implicit focus,
activation, or submission; native parameterized-form submission and cancellation
through exactly one click on the currently registered real Submit or Cancel
button; disabled, unrealized, disposed, and closed-scope rejection;
accessibility-name and declared accessibility-description
observation through its stable visual
index. Scrolling a noninteractive node must preserve the currently
focused control, hiding the renderer surface must make visibility assertion
fail, an unfocused action must make focus assertion fail, a disabled action
must make enabled assertion fail, selection mismatch must fail without changing
focus, and mismatched native text or accessibility name must fail exact ordinal
comparison without moving focus or activating
anything:

Control-fixture and presentation-probe lifecycles are isolated. `--verify-controls`
mounts, patches, audits, and exits without requiring presentation-only fixture
fields or starting wait tasks; only `--verify-focus-retention` initializes the
full presentation probe state. This keeps the four NativeAOT control fixtures
independent from the candidate 62-atom automation fixture.

```bash
cargo run --quiet -p leselang-ui \
  --example render_presentation_conformance_fixture -- \
  apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json

dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.RendererConformance/Leserpent.RendererConformance.csproj \
  --no-build -- \
  apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json
```

`Leserpent.RendererCore` is a pure library and owns no command, persistence,
transport, endpoint, adapter, or process-entry logic. The separate
`Leserpent.RendererConformance` executable owns only bounded fixture loading and
semantic equality checks.

## Desktop control slice

Build the Avalonia 12 desktop shell and verify its real control tree without
leaving a window open:

```bash
dotnet restore \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --locked-mode

dotnet build \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --no-restore

dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --no-build -- --verify-controls \
  apps/leserpent-avalonia/fixtures/renderer-conformance-v1.json
```

Omit `--verify-controls` to open the desktop window. Column, heading, text,
runtime card, workspace, section, history, log, debugger, and action nodes map to semantic
Avalonia controls. Stable node IDs and accessibility metadata map to Avalonia
Automation properties. Buttons only emit their action node ID; command lowering
remains in the shared Rust boundary.

Launching `Leserpent.Avalonia` without arguments is the normal desktop product
entry. It opens a topology Hub rooted at the desktop client. Local Orchestra and
every saved `leserpentd` authority are separate daemon cards; opening a card
creates or reuses that authority's independent session window without closing
the Hub or another daemon session. The Hub loads a bounded non-secret connection
catalog from local application data, and old single-profile state is migrated
atomically on first use. `+ Add daemon` creates another authority branch, while
each remote card has independent Open and Manage actions. Every daemon card
performs a bounded read-only `runtime_list` query and renders up to six owned
gewyvern runtime children with live revision and refresh state. Topology loading
is limited to four concurrent authorities, is cancelled with the Hub window,
and falls back only to the endpoint-bound private snapshot cache. While the Hub
is open, cards refresh every 30 seconds without overlapping a card's active
query. A renderer-neutral state machine distinguishes live, cached, retained,
and unavailable topology: a transient failure keeps the last child tree visibly
stale instead of deleting it, and a response with an older revision is rejected.
Each live refresh composes a strict authority `health` proof with `runtime_list`
in parallel. A card cannot become live unless the daemon is ready, owns the
protocol-v1 authority, and reports internally consistent queue counters. Queue
pressure is visible on the card; cached snapshots never invent missing health.

**Compare captures** can [read two registered instances](../../LESERPENT.md#compare-connected-captures)
through these same authenticated transports. Select a daemon and an instance
on each side. Cached and retained cards are not offered. The modal comparison
pauses periodic card refresh while open; each request still checks the actual
registration revision. Closing the dialog resumes refresh. Switching to
saved files clears the live result and its history. See the [loopback desktop test](../../docs/development.md#leserpent-session-comparison).

The [timeline](../../LESERPENT.md#read-the-timeline) shows two pairs of
endpoint ticks on one unadjusted axis, plus each span's duration and event
count. The estimated B-minus-A offset and conditional order are separate
from the recorded spans. An input change immediately retires the current
result, card and approval. An empty window or unavailable peer never
reuses old ticks. **Previous comparison** is a collapsed, window-only
summary, not another selectable input. It omits file names, source labels,
session identifiers, rule results and receipts. **Compare and verify**
rereads both sides before checking the new display once. If the evaluator
is missing, the comparison remains available.

[Continue checks](../../LESERPENT.md#continue-after-an-edit) rereads after
an edit or continues the displayed comparison. It uses fixed local Lese
reads for outstanding rows only. The optional planner sees a narrowed
card, not the local checklist. An old receipt cannot verify a new view.

Since 2.9.9, **Hub → Compare captures**
keeps [Take over](../../LESERPENT.md#take-over-a-review) below the scrolling
form during comparison, row checks and proposal review. You can edit
immediately; late replies cannot change the result. Once the old read
finishes, **Compare captures** leaves you in control. **Hand back and
continue** always rereads both inputs, reevaluates any selected rule
and checks only outstanding rows locally, without calling a model or
reusing an approval. **End without running** starts no work.

You can take over again during hand-back. Both release buttons stay
disabled until the previous hand-back finishes, even if its last check
has already stopped. A late reply cannot finish the interrupted row,
replace a newer edit or follow you into a reopened review.

**F6** from a button moves focus between the form and the bottom bar.
Returning to the form never scrolls back to a button that has gone off
screen. The two source selectors precede the actions; results are separate
so expanding A's details does not move B's inputs. The desktop accepts
the [UTC times shown in the source rows](../../LESERPENT.md#compare-saved-captures)
as well as milliseconds. Both use the same numeric cutoff for reads and
checkpoints. A missing or invalid required revision points back to its field.

**Why these checks?** explains the last comparison in the open window.
The [one-millisecond example](../../LESERPENT.md#continue-after-an-edit)
shows why a gap can appear without shortening the recorded interval.
**Continue checks** and **Hand back and continue** identify invalid inputs
and show the resulting checklist or unconfirmed read, unless you have
already moved on to another part of the window.

Changing the desktop language updates the open review, including the
previous observation and explanations. It does not reread files, repeat
a check, change who owns the review or approve a pending proposal. A
verified receipt belongs to the comparison, not its translated label.
See the [review regression results](../../project/status/evidence/leserpent_review_consistency_20270101.json)
and [multi-window and retake tests](../../project/status/evidence/leserpent_review_races_20270101.json)
for the local checks and their limits.

[Remember progress](../../LESERPENT.md#continue-after-reopening) is an
opt-in, single-review desktop feature. When saved work is available on
opening, the Hub offers **Restore selections** above the fresh inputs.
It must reread the inputs before it can offer a shorter checklist.
The standalone file window cannot resolve connected instances; reopen
the comparison from the Hub after both connections are ready.

Two windows can review the same files independently, but their saved
progress is not merged. A conflicting write leaves the on-screen inputs
available for inspection and stops saving in that window. A failed close
does not withdraw a completed verification of the unchanged comparison.
See the [shared-profile and interruption checks](../../project/status/evidence/leserpent_review_checkpoint_races_20270101.json)
for the difference between a committed save and its acknowledgement.

Under the timeline, [Verify readback](../../LESERPENT.md#verify-a-timeline-readback)
is local. The separate [proposal panel](../../LESERPENT.md#propose-one-timeline-read)
prepares a value-free card before any optional OpenAI call. Pasted JSON
and generated proposals share the same local preflight and one-read
approval. Neither an API key nor model access is required for comparison.
For a local demo, run the desktop executable with
`--compare-saved docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json`
from the repository root. Replace either path with `-` for a missing
side. This opens the comparison without loading any saved connections.
Use the Hub file picker instead of command-line arguments for private paths.

**Lese check** opens the [single-card rule editor](../../LESERPENT.md#check-a-hub-card-with-lese).
It reads the projected card, not a new network query. See the
[read-only host](../leserpent-lese/README.md#hub-card-rules) for fields,
source-build prerequisites and the `--verify-hub-lese` desktop probe.
The rule editor keeps the action row in view. Tab to a long explanation
or diagnostic to read it with the arrow keys, Page Up/Down, Home or End.
The probe exercises the minimum 390 × 420 window with eight built-in
languages and four synthetic text sizes, not operating-system zoom.

The Hub search field filters daemon identity and the runtime name, ID, tags, or
status across every loaded authority. Matching a daemon retains its complete
bounded preview; matching a runtime retains that child beneath its owning
daemon. The renderer-neutral `RemoteRuntimeSearch` policy bounds input to 128
characters and is shared with desktop, mobile conformance, and the connected
fleet projection. Filtering is local-only: it does not query a daemon, mutate a
snapshot, or weaken the authoritative revision fence. `Ctrl+F` or `Cmd+F`
focuses search. Escape clears a nonempty field, including spaces, before it
can close the Hub. Clearing the field cancels any pending search. F1, F5 and
Escape require no modifiers. F5 or `Refresh all` refreshes every daemon card. A
global refresh is single-flight: operator, startup, and periodic requests join
the active operation, as do duplicate per-daemon requests. The control exposes
its busy state and reports a live/stale/unavailable completion summary unless
a newer message is already visible. A timer joining a card or the whole batch
cannot reclaim that message. The renderer-neutral
`RemoteTopologyRefreshCoordinator` owns this policy in `Leserpent.RemoteClient`:
it accepts at most 65 unique authorities (64 saved remotes plus local
Orchestra), admits four loaders concurrently, rejects non-terminal outcomes,
and prevents a cancelled queued request from reaching its loader. Avalonia owns
only presentation state; desktop remote and mobile conformance execute the same
coordinator. Verify the strict wire
projection with
`--verify-remote-topology`, the shared policy with `--verify-remote-filter`, and
the real Hub control tree with `--verify-hub-topology`.

Since 2.9.9 the desktop also accepts [`--desktop-lese`](../leserpent-lese/README.md#desktop-actions)
for an explicitly opened standard-I/O session on the real Hub. For a disposable
Hub, use `--verify-desktop-lese --stdio` instead. `--verify-desktop-lese` alone
runs the native window regression with a sample catalog and an already chosen
stream. Both verifiers need the matching `leserpent-lese` beside the desktop
executable. They do not launch a daemon or use your settings. The verifier
uses two independent sample feeds. It checks the card rule editor, the
selected session and the exact workspace window even if opening is delayed.
The basic probe opens inert destinations. The extended probes below give
selected windows an isolated sample authority, never a real service.

**Instance controls live inside the fleet.** Open the daemon in the Hub.
Each matching runtime card contains a native [instance panel](../../docs/leserpent-product-lese.md)
with its own ID, revision, actions and feedback. Work sessions and individual
unregistrations go to that daemon. The browser console is optional. The
product profile requires a matching `leserpentd` as a local proposal compiler.

For the [saved review workflow](../leserpent-lese/README.md#saved-review)
put the matching `leserpentd` beside the executable as well. It is used as
an offline reader, not a running daemon. Add
`--review <absolute-path-to-docs/examples>` to `--verify-desktop-lese`
to include the review controls, condition changes, explanations, takeover
and handback. The repeatable test supplies picker selections and scripted
responses to its own confirmation dialogs. It uses a disposable progress
store, synthetic account and source choices, and an in-memory proposal.
The separate `--verify-desktop-lese --stdio` session opens real system
pickers and never accepts paths from Lese. Neither verifier has a live
model provider or credential writer. The normal desktop can request a
decision but cannot answer a confirmation through Lese.

The current source maps the [audited desktop actions](../../docs/leserpent-gui-function-chains.md#lese-action-parity),
not every control in a secondary window. Choosing a connected source
does not read it; `review.compare()` still requires saved files. A
`requested` response in the original desktop profile records a refresh or
account request only. A wizard is manual after opening. The separate product
profile can report the initial acknowledgement of a user's submission, not
prove the service finished. For a saved read that should remain cancellable,
see the [pending and final receipts](../leserpent-lese/README.md#saved-reads-and-cancellation).

For [protocol review](../../docs/leserpent-protocol-review.md) the same
probe opens a saved summary. Put a matching `gewyvern` beside `leserpentd`
to also recompute the 14 synthetic reports. Without it the probe checks the
unavailable state. The macOS build option is
`cargo dev package desktop --with-protocol-reader`. The reader is not
required for the default bundle or two-source timeline.

If a refresh fails, the card marks its previous data as retained, or shows
unavailable when it has no snapshot. Retry with F5. Closing the Hub stops its
timers and prevents pending loads from starting. An already running loader
may still finish, but cannot update the closed window. After a refresh, use
the buttons on the current card: an older accessibility reference cannot
open a replacement row, even if its ID and revision are unchanged.

While a refresh button is busy, its place in the keyboard order stays the
same. Tab and Shift+Tab still reach the neighboring controls. When Refresh
or Open finishes, focus returns to the button unless you have moved on.
If you open the Learning Center with F1 during a refresh, closing it returns
to the same runtime on the same daemon, even if the rows were reordered.
If that row disappeared, focus goes to search instead. Scrolling it out of
view while reading the tutorial keeps your new position. Paging during a
refresh also keeps you in the reading area when the results arrive.

At the minimum 680 x 520 window size, the heading, starter actions, filter and
cards share a scroll area. The status stays below it. Tab to a long status and
use the arrow or page keys to read it. Scrolling a control completely offscreen
moves keyboard input to the reading area; Cmd+F or Ctrl+F reveals search again.
In the Hub, Learning Center and language settings, press and release Space
on the same button. Moving focus or replacing the button before you release
the key does not activate the new target.

The Hub opens with a visible `Choose where to begin` card instead of treating
every lifecycle command as an equal first step. In this checkout, start with
`Open Local Orchestra` or use `Compare captures` to read two saved files
without an account or a connection. `Quick tour`, `Add daemon`
(connect an existing service), and `Deploy daemon` (install on another host)
remain directly reachable. Provisioning and destructive retirement controls are
grouped under the collapsed `Advanced lifecycle actions` disclosure. Opening the
Hub itself performs no connection, deployment, authentication, or mutation.

The visible `Quick tour` control, F1, and the macOS `Learning Center...`
application-menu item open the same singleton native tutorial window. Its six
offline steps explain the client/daemon/runtime topology, first authority,
runtime workspace, focused diagnosis, mutation fences, and Leselang equivalence.
The tutorial is read-only: it never connects, deploys, or executes a command.
Every selector and navigation control has a stable Automation ID, name, and help
text. Use 1 through 6 (including the number pad) to jump, Left/Right to
move in visual order, and Home/End for the first/last step. Keyboard focus
follows the selected step. The underlined number marks the current lesson;
the light outline with a dark inner edge marks keyboard focus. The step label,
progress and navigation stay outside the scrolling text. The introduction
comes first on step one and follows the lesson on later pages. Up/Down scroll
by small increments. Page Up/Down adjust the overlap for the actual line
at the page edge, even for headings taller than half a screen. Changing steps, translation
or reading direction starts at the top. Reselecting a step or changing a
preference without changing the displayed tutorial keeps the reading position.
Escape closes the tour. Modified keys stay with the platform. Check the key
mapping with `--verify-desktop-lifecycle` and the real control tree with
`--verify-desktop-tutorial`. The repository-level
[Desktop tutorial](../../docs/book/tutorial-leserpent-desktop.md) continues from
this offline orientation into Local Orchestra, topology, workspaces, and
canonical Leselang without requiring an account.

The Hub's visible `Language...` control and the macOS application menu open the
same singleton native language settings window. The selector contains `Follow
System` plus the same 30 official locale identifiers as the Web console: 8
built-in locales and 22 official `core-ui` language-pack locales.
**Follow System** previews the language resolved from the system at startup,
even if the current preference pins another language. The review area
distinguishes a pending choice from the active preference, including when
both resolve to the same language. The Apply button and Cmd+Enter on macOS
or Ctrl+Enter on Linux save only a changed preference. A pack operation
in progress blocks both. Escape closes an open list first; Cancel discards
the pending preference, not completed pack changes. The selected
preference is the only value stored in private
`desktop-language-v1.json`; it contains no endpoint, token, account, or daemon
identity and is written through a bounded, unknown-field-rejecting, atomic
schema. Changing the language updates the existing Hub from its current snapshots.
It keeps the filter, expanded actions and open lesson, without reloading cards.
The native menu is rebuilt and open tutorial, remote session and runtime windows
update their labels. Automation IDs and typed actions stay stable.
The Avalonia renderer resolves `LocalizedText.Key`
through the desktop catalog instead of displaying `Fallback` unconditionally;
unknown keys still use the validated English fallback. Arabic, Hebrew, and
Persian select native RTL flow direction. English remains the complete fallback
baseline. All eight built-in locales now carry an explicit 85-key native-shell
catalog with Web-aligned terminology. All seven non-English built-ins also cover
the exact 26-key core semantic UI-IR set for runtime lists, workspaces, logs,
capabilities, history, and deployment forms; per-locale native `TextBlock` probes
verify both visible and accessible text. All eight built-ins also cover the
complete six-step tutorial. Connection/forget, reverse deployment,
gewyvern provisioning/retirement, daemon retirement, startup recovery, the Team
Silvortex account card, the remote daemon shell, and remote operation/Leselang
controls, plus the runtime child workspace, Orchestra plan/control/history
workspace, debugger live execution, the existing-runtime registration editor,
Hub dynamic cards, and Learning Center,
are complete specialist domains.
Their exact 33-key, 46-key, 43-key, 45-key, 37-key, 9-key, 37-key, 56-key,
57-key, 78-key, 72-key, 33-key, 49-key, 242-key, and 61-key catalogs bring the
non-English built-in semantic set to 924 keys. One shared strict validator
rejects missing/extra keys, malformed placeholders, controls, or oversized
values. Native controls have eight-locale layout probes, and live language
changes reproject labels, controlled phases, status, accessibility, and flow
direction without changing endpoints, operation identities, operator input,
credentials, or raw error values. Account authentication decisions remain typed
session state; localization only projects their presentation code and wraps an
already bounded diagnostic. Remote feed, authority-health, admission, and
mutation-failure text likewise project typed shared-client facts; remote IDs and
bounded diagnostics stay opaque. Workspace change, severity alert, live-refresh,
filter, diagnostic-export, and query-failure text are also projected from typed
facts; runtime IDs, paths, log bodies, and remote failure detail are never
translated. Hub topology phases, refresh summaries, runtime status, and shared
authority-health facts use the same typed boundary while operator-supplied names,
endpoints, and identities stay opaque. The offline remote-shell verifier measures
all eight built-in
locales at compact and wide widths, 32 confirmation/form layouts, 16 existing-
runtime registration layouts, and eight runtime-workspace layout envelopes
without starting a network client. The Hub
verifier also measures account and dynamic topology cards across all eight
built-ins at the minimum desktop envelope. The tutorial verifier measures all 48
locale-step layouts, navigation semantics, and accessibility across the same
eight locales.
The language window can download, install, or remove a pack for any of the 22
downloadable locales. `Daemon catalog source` explicitly selects local
Orchestra or a saved daemon, then `Download selected` uses only that HTTPS
origin and its saved CA. The read-only content client never loads or sends the
daemon bearer/admin credential, rejects redirects and cross-origin paths, caps
catalog responses at 128 KiB, and requires a strict complete v1 catalog.
The Rust daemon embeds the exact catalog and pack roster behind public GET-only
routes that reject `Authorization` and `X-Leserpent-Admin-Token`; the managed
Web host applies the same credential-domain fence. A successful native download
therefore proves that no control-plane credential crossed into content fetches.
Desktop consumes the same `leserpent.language-pack/v1` format and retains the
exact 18-key `core-ui` compatibility baseline used by Web. The 22 current
official v1.2.0 artifacts carry an exact 42-key set that also localizes
browser-following language selection, the pack center, day/night/system theme,
fleet refresh/filter, and child-window controls. It rejects built-in-locale
replacement, unofficial or mismatched metadata, duplicate JSON properties,
arrays, oversized/deep key trees, and files over 256 KiB. Catalog downloads
bind SHA-256, locale, and version before installation; picker streams are read asynchronously and
directory enumeration is capped before sorting. Accepted files are written atomically into a
private per-user directory, and a malformed sibling is ignored without blocking
other installed packs. Pack text overlays only mapped presentation keys and all
missing text continues to use the built-in English fallback. A file selected
locally is structurally validated but is not represented as catalog-authenticated.
Closing the language window cancels an active download, and a single-operation
fence prevents import/download/remove races.
The six candidate built-in translations and both 12-key downloadable expansions
remain pending native-speaker review on a transparent post-2.0 quality track,
while the 22 packs stay intentionally partial beyond their exact 42-key
official set. This does not block the complete typed localization machinery. Run
`--verify-desktop-localization` for the catalog/persistence contract,
language preview matrix and shortcuts. It drives the same Avalonia form
without mounting a window, including a failed save and an explicit retry
in a temporary directory. `--verify-desktop-lifecycle` exercises the
detached tutorial controls across 48 locale-step combinations. Neither
command checks a native popup, visual layout, focus or actual scrolling.
See [the 2.9.5 offline record](../../project/status/evidence/leserpent_desktop_review_20261227.json).

For a windowless layout check, run the built desktop executable from the repository
root with `--verify-desktop-readability`. Repeat with
`--verify-desktop-readability apps/leserpent/src/Leserpent/wwwroot/language-packs`
to include the 22 local packs after the catalog and temporary-store checks. No
download or user preference is needed. The second run still uses English for
missing keys; only eight languages have complete built-in tutorials.

For each of the 30 preferences, the probe lays out the six lessons plus a pending
selection and a long error at 100%, 125%, 150% and 200% synthetic text sizes.
Each sample goes from default to minimum size and back. It checks shaped text,
the option-label template, space for keyboard outlines, fixed navigation and
the reading area. A detached `ScrollContentPresenter` exercises the same
scroll calculations as the live views. The probe checks that both paging
directions expose every line, including the end of long error messages.
It does not mount a native window or test system zoom, popup placement,
screen-reader output or physical input. See the [layout baseline](../../project/status/evidence/leserpent_desktop_readability_20261227.json)
and [paging follow-up](../../project/status/evidence/leserpent_desktop_paging_20261227.json).

When the language form overflows, Page Up/Down on a closed picker focuses
the scrolling form. Tab brings the picker back. Scrolling a field completely
out of sight moves keyboard focus to the form; resizing or changing text
size instead keeps the active field visible. With focus in overflowing
feedback, Up/Down and Page Up/Down scroll only
the message and pending choice. Home/End reach its bounds. These actions
do not apply the choice or retry a failed save. Use
`--verify-desktop-language-controls` for native feedback focus and scrolling,
the real 31-choice and import/download/remove control tree, all eight built-in selector
layout envelopes, the temporary catalog-bound download roundtrip, and all seven
non-English localized UI-IR control proofs.

Run `--verify-desktop-tutorial` and `--verify-desktop-language-controls`
in a graphical session. Each reuses one minimum-size native window for the
same 30 preferences and four synthetic sizes as the no-pack detached run.
Look for `native_samples=720` and `native_samples=240`, respectively, with
`native_page_roundtrip=true` and exit code 0. Closing a window during the
sample sweep interrupts the check. The probes route keys from the current
Avalonia focus and check the rendered focus outline and scroll binding.
The language check also opens compact windows with a temporary pack store
and in-memory callbacks. `language_pack_focus=true` requires keyboard access
to the source menu and actions, focus recovery after removal and completion,
and no focus theft during reading, timeout, retry or keyboard cancellation.
They do not send physical keystrokes or test spoken output. See the
[macOS window comparison](../../project/status/evidence/leserpent_desktop_native_20261227.json)
for the separate macOS keyboard and wheel automation pass.

`--verify-remote-shell-controls` verifies typed remote presentation, live
language reprojection, compact overlap protection, wide layout, and localized
refresh/deployment dialog and runtime-workspace envelopes without network access.
`--verify-desktop-connect-controls` additionally verifies localized connection
controls, confirmation layouts, live language reprojection, and the side-effect-
free connection test. `--verify-bootstrap-controls` verifies the localized
reverse-deployment layout and live status reprojection alongside its complete
confirmation-gated submit, inspect, bind, and promotion sequence.
The provisioning control verifier applies the same proof to immutable
provisioning and runtime IDs, bounded same-attempt observation, and terminal
registration. `--verify-retirement-controls` extends it to the destructive
runtime-retirement path, including immutable retirement/provisioning/runtime
identity and a proof that the observation ceiling emits no additional request.
`--verify-daemon-retirement-controls` applies that proof to the bootstrap-bound
daemon path. `--verify-startup-error` measures the token-redacted recovery
window in all eight built-ins. `--verify-hub-topology` checks the minimum Hub
window with synthetic cards, localized account and action labels at four text
sizes, search after scrolling, paging through long feedback and a language
change with a tutorial open. `--verify-desktop-language-controls` also checks
provider cancellation and completions arriving after settings close and reopen.
None of these checks requires a live account or a daemon.

All four lifecycle verifiers also inject a request that deliberately ignores
cancellation, close its native window before the non-terminal success arrives,
and prove that the late snapshot is dropped. The close fence prevents polling
from restarting or controls from locking after teardown, while the cancellation
source is disposed only after the in-flight continuation has settled.

Opening a runtime child follows the same renderer-neutral boundary. The
`RemoteWorkspaceLaunchCoordinator` validates runtime IDs, bounds active plus
pending workspaces, coalesces repeated requests to the newest required
revision, and waits for an authoritative snapshot rather than a newer heartbeat.
An older duplicate cannot open or rule out a workspace prematurely. A stale
or stopped session cancels queued launches and rejects new ones. Reconnecting
does not replay them. You can still return to an already open window.
Desktop remote and mobile conformance check this same launch contract.

The Hub acknowledges a **request**, not an open window. With several requests,
the session shows the latest outstanding one and can return to an earlier
wait when the newer one finishes first. A successful open does not erase a
sibling removal. The notice shows one such removal, not a history. Dismissing
it silences that group of messages without cancelling the requests.

### Team Silvortex account

The [shared-service intake (中文)](silvortex-service-intake.zh-CN.md) lists
the requested staging registration, data boundaries, and desktop acceptance criteria.
Platform maintainers track the handoff in [platform issue #3 (private)](https://github.com/Team-silvortex/silvortex-platform/issues/3).

The Hub account card is an optional native OIDC client. An unconfigured or
unavailable account service never blocks local Orchestra or saved daemon
connections. Team Silvortex Platform registers the reviewed `leserpent` /
`leserpent_desktop` profile as the fixed public client
`svx_client_leserpent_desktop`. A formal macOS deployment embeds its public
HTTPS issuer in the signed application bundle at packaging time. Flat
development builds and Linux validation may instead provide it through the
environment:

```bash
export LESERPENT_SILVORTEX_ISSUER=https://id.example.invalid/
```

`id.example.invalid` is a non-resolving documentation placeholder; replace it
with the reviewed production origin. A packaged macOS app fails closed if an
issuer, client, callback, or insecure-HTTP environment override is present,
rather than changing its bundle-owned registration.

Register the exact callback
`http://127.0.0.1:43817/oidc/callback` for that client. The port defaults to
`43817`; changing it requires a matching platform registration. Self-hosted or
development providers may override the reviewed client with
`LESERPENT_SILVORTEX_CLIENT_ID` and the callback port with
`LESERPENT_SILVORTEX_CALLBACK_PORT`. Plain HTTP
issuers are rejected except for a loopback development issuer with
`LESERPENT_SILVORTEX_ALLOW_INSECURE_HTTP=true`.

Sign-in opens the system browser and uses authorization code with PKCE S256,
state, nonce, an exclusive loopback callback, strict same-origin discovery,
RS256/JWKS verification, MFA assurance, and UserInfo subject binding. The
rotating refresh token, its verified subject and the original session cutoff
are persisted together in an issuer/client-scoped record under
`org.gewyvern.leserpent.silvortex` in macOS Keychain or Linux Secret Service;
access and ID tokens remain process-local. Every current local, self-hosted, and
remote core workflow is MIT-licensed, open source, free, and available without a
Team Silvortex account. Existing core capabilities cannot be moved behind an
account or subscription. Sign-in is reserved for newly introduced future hosted
services; sign-in alone grants no service access without an explicit
subscription entitlement.
Team Silvortex account identity does not replace endpoint-bound `leserpentd`
credentials. The native account card
maps typed session status into the same strict eight-language catalog used by
its visible actions and accessibility metadata; raw bounded failure detail is
only a format argument and never drives authentication state. Verify the
offline protocol and cryptographic contract with `--verify-silvortex-account`,
and its eight-locale Hub layout with `--verify-hub-topology`.

Refresh is serialized across app instances. Before sending a single-use
credential the client atomically replaces it with a non-secret in-flight
marker. A crash or lost response after dispatch requires interactive sign-in;
the old credential cannot be retried on restart. Discovery failure before
dispatch does not spend the credential. Old unbound records require a new
login. A refreshed ID token must have the same issuer/subject, a valid
signature and MFA assurance, and no nonce; initial login requires the nonce.
The 30-day provider retention period is **not** a login duration: the original
server session can end sooner and is capped at 12 hours. Local sign-out clears
the vault before best-effort revocation; it does not end browser SSO. There is
no dependency on backchannel logout for this native registration.

For LAN acceptance, run the packaged executable with `--verify-silvortex-lan`.
It checks the fixed port, cancellation and port contention, uses isolated
synthetic identities in separate processes to exercise the real macOS
Keychain, then uses the app's normal HTTP client to verify discovery and load an
RS256 public key. It does not open the browser, send real credentials, inspect
the user's account entry or prove real MFA. Verify the default system browser
separately; do not bypass a certificate warning. Only an interactive run and
actual Hub relaunches with the approved test account can complete acceptance.

Before pointing a build at a new platform deployment, compare its registration
file with the desktop client. From the Gewyvern checkout with the platform
checkout alongside it:

```bash
Leserpent --verify-silvortex-platform-policy ../silvortex-platform/contracts/leserpent/native-identity-policy.json
```

This reads one local file: no issuer, network, browser, vault, or credentials
are needed. It exits 0 for a matching v1 contract, 1 for rejected or unreadable
input, and 2 for incorrect usage. The offline CI baseline is a copy of the
[platform policy at 241aa7f](https://github.com/Team-silvortex/silvortex-platform/blob/241aa7f938c1a34b100ecc0605fc19c7ff148c5e/contracts/leserpent/native-identity-policy.json)
in [the desktop fixtures](fixtures/silvortex-native-identity-policy-v1.json).
When updating that baseline, check the new upstream file first and record its
revision here. A match proves neither that a deployment applied the registration
migration nor that a user has signed in or has a subscription.

Verify the MIT, zero-price, account-independent core and future hosted-service
subscription boundary without a network or account session:

```bash
Leserpent --verify-product-access-policy
```

The registered provider path has a retained disposable-database proof at
`../../docs/fixtures/leserpent_silvortex_oidc_provider_shadow_linux_x86_64_20260810.json`.
It covers the reviewed client through login, refresh rotation/replay containment,
and consent revocation. It does not replace the deferred hosted-service proof
of a real system-browser login, platform credential-vault restore, and local
desktop logout on each supported host. That proof is required before the first
future hosted subscription service, not for the account-independent 2.0 core.

The packaged desktop now owns that release-facing proof runner. Validate its
offline safety contract with:

```bash
Leserpent --verify-silvortex-account-proof
```

Then close every ordinary Leserpent process, sign out any existing Team
Silvortex account, and run the packaged NativeAOT executable with an absolute,
nonexistent output path. On macOS the reviewed issuer must already be embedded
in `Info.plist`; an environment-only flat binary is deliberately rejected:

```bash
/Applications/Leserpent.app/Contents/MacOS/Leserpent.Avalonia \
  --prove-silvortex-account "${TMPDIR:?}/leserpent-account-proof.json"
```

Run the producer only from the final signed bundle, then validate the result
against that exact bundle through the independent native release verifier:

```bash
cargo run --bin gewyvern_leserpent_release -- account-proof \
  --app /Applications/Leserpent.app \
  --evidence "${TMPDIR:?}/leserpent-account-proof.json"
```

The runner refuses client/callback overrides, JIT builds, existing account
credentials, existing output files, and linked output directories before it
opens the browser. It signs in through the production session, creates a fresh
session that restores and rotates the protected refresh credential, signs out
through the production path, verifies that the platform vault is empty, and
writes one private atomic JSON result. Provider origin, account identity,
credential values, and credential digests are never retained. A failed run
cleans any credential it created and emits no passing evidence.
The v2 evidence binds both the final executable SHA-256 and the SHA-256 of the
exact `Info.plist` bytes used to resolve its account configuration. The Rust
verifier strictly rejects unknown or duplicate JSON fields, non-canonical
digests, unsafe privacy/authority flags, or any later executable/plist drift.
Changing either bound file requires a new functional run; code-only verifier
success does not replace the real production login proof.

`Deploy daemon` opens the native reverse-deployment workspace. It selects one
saved authenticated daemon as the deployment authority, accepts only a target,
SSH port, stable bootstrap ID, and opaque `vault:ssh:*` handle, and requires an
explicit confirmation before calling `POST /v1/bootstrap`. The workspace polls
the public handoff over ordinary wire-v1 and enables `Verify & bind session`
only after the authority publishes `Bootstrapped`. Every operation revalidates
the selected catalog entry and reloads its platform credential; raw passwords,
private keys, session tokens, and CA material never enter the form or bootstrap
IR. Verify the strict client codec with `--verify-bootstrap-client` and the real
control sequence with `--verify-bootstrap-controls`; the latter also measures
all eight built-in language layouts and proves that language changes preserve
the target host and opaque credential handle.

On macOS and Linux, set `LESERPENT_BOOTSTRAP_CONFIG` to the absolute private
origin-config path before launching the desktop app to make Local Orchestra a
deployment and daemon-retirement authority. The managed local daemon receives
that config plus a private app-owned trust root. After server-verified binding,
`Add to Hub` reads
the endpoint-bound CA record from that root, resolves the `vault:leserpentd:*`
session handle from the Rust-compatible platform secret schema, proves target
TLS/token health, then stores the target token and secret-free profile. Automatic
promotion currently requires the config's default secret service
`org.gewyvern.leserpent.adapters`; remote deployment authorities can complete
binding but cannot export their local trust or session stores into the desktop.
Promotion never performs global trust collection: the Hub owns that operation
because only it can retain the complete saved-daemon set together with the live
Local Orchestra authority.
Verify the transaction with `--verify-bootstrap-promotion`.

`Provision gewyvern` opens the separate runtime-provisioning workspace for a
saved authenticated daemon authority. It requires a stable provisioning ID,
runtime ID, SSH target, opaque `vault:ssh:*` handle, and explicit confirmation
before calling `POST /v1/provisioning`; it never calls the existing
`runtime.deploy` debugging-pipeline operation. Submission locks the complete
identity, then performs at most 30 automatic observations by replaying the exact
request. Manual refresh observes that same attempt. A failed terminal state tells
the operator to remediate and choose a new provisioning ID, while a registered
state refreshes the Hub topology. The native verifier also measures all eight
built-in language layouts and proves that live language changes preserve the
complete provisioning identity and opaque credential handle. Verify the strict
codec with
`--verify-provisioning-client` and the native control sequence with
`--verify-provisioning-controls`.

`Retire gewyvern` opens the matching destructive workspace for a runtime owned
by an authenticated daemon authority. It requires stable retirement,
provisioning, and runtime IDs, the original SSH target, an opaque `vault:ssh:*`
handle, and explicit confirmation before calling `POST /v1/retirement`.
Submission locks the complete identity and bounded observation replays the exact
request. The UI only reports credential presence, never the handle. A completed
state refreshes Hub topology only after service retirement and atomic runtime
unregistration; a failed state explicitly preserves the runtime registration
for recovery and requires a new retirement ID for a corrected attempt. The
native verifier measures all eight built-in language layouts and proves that a
live language change preserves the complete retirement identity, target, and
opaque credential handle while reprojecting controlled progress text. Verify
the strict codec with `--verify-retirement-client` and the native controls with
`--verify-retirement-controls`.

`Retire daemon` is a separate destructive workspace for a `leserpentd` service
created by reverse bootstrap. The desktop submits only the original bootstrap
ID, a stable retirement ID, an opaque `vault:ssh:*` handle, principal, and
explicit confirmation to `POST /v1/daemon-retirement`. Host, daemon ID,
generation, and install profile are derived from the server-side
`SessionBound` checkpoint and cannot be entered in the form. The complete
identity locks after submission, automatic observation is bounded to 30 exact
request replays, and status never renders the credential handle. Successful
service retirement refreshes Hub topology but deliberately does not delete a
saved connection or credential without a separate operator action. Verify the
strict AOT codec with `--verify-daemon-retirement-client` and the native controls
with `--verify-daemon-retirement-controls`; the latter also proves all eight
built-in layouts and live status reprojection without changing operation IDs.

On macOS and Linux, `LESERPENT_GEWYVERN_PROVISIONING_CONFIG` may point to the
absolute private `gewyvern-provisioning-config` file before app startup. Local
Orchestra then receives that shared native daemon origin config and appears as
both a provisioning and retirement authority; without it, the Hub offers only
saved daemon authorities and does not pretend the local service can mutate a
Gewyvern installation.

Runtime children are direct workspace actions. Selecting one creates or reuses
its owning daemon session, but the workspace is not opened from the Hub's query
projection. The request remains bounded and pending until that daemon session
receives an authoritative event snapshot whose snapshot revision is at least the
Hub topology revision. Heartbeats, stale/cache-only state, removed runtimes, and
cross-daemon session state cannot release this fence.

A submitted connection token is validated and stored under the canonical HTTPS
origin in macOS Keychain or Linux Secret Service; leaving it blank reuses an
existing platform credential. The input is cleared immediately after
submission. The catalog is atomically written with private permissions and never
contains a token, and no token enters cache or UI IR; fixture paths remain
test-only entrypoints. Verify the persistence contract with
`--verify-desktop-profile` and the real setup controls with
`--verify-desktop-connect-controls`.

Remembered CA files are not referenced in place. Leserpent accepts exactly one
UTF-8 PEM certificate with CA basic constraints and, when present, certificate-
signing key usage. It canonicalizes the public certificate into the private
`trust-v1` application directory under its SHA-256 fingerprint, writes it
atomically with `0600` file and `0700` directory modes, and stores only that
managed path in the profile. Existing external-path profiles migrate on startup.
The fingerprint filename and canonical certificate bytes are revalidated before
every prune, so replacing a retained managed file with another valid CA fails
closed without deleting neighboring state. Hub-owned collection snapshots at
most 128 entries, validates the complete retained set and directory first, then
prunes stale managed CAs and recognized crash-temporary files while refusing
unknown entries and links. Run `--verify-desktop-ca-store` for the full positive
and negative contract.

Profiles promoted from reverse bootstrap retain a
`vault:leserpent-ca:*` handle plus its private trust-store root instead of a CA
path. The RemoteClient reader accepts the Rust record format, rejects unknown
fields, links, non-private modes, digest replacement, and endpoint mismatch,
then imports the validated CA through the same managed store. Path and handle
sources are mutually exclusive. `--verify-desktop-profile` and
`--verify-desktop-ca-store` cover both profile modes.

After startup, `Connection...` in the native macOS application menu or the
connection button in the remote status bar reopens the same secure setup flow.
A replacement session must be constructed successfully before the current
session closes. `Forget saved connection...` requires a second confirmation,
revalidates that the on-disk profile has not changed, and removes only that
canonical endpoint's Keychain/Secret Service item plus the non-secret profile;
environment variables and other endpoint credentials are untouched. Verify the
maintenance boundary with `--verify-connection-maintenance` and both real
Avalonia control surfaces with `--verify-connection-management-controls`.

Remote startup validation failures open a bounded, token-redacted error window
instead of terminating with an unhandled exception. `Escape` and the explicit
close button exit with status 2. Its fixed shell and empty-diagnostic fallback
use the strict eight-language startup-recovery catalog, while a concrete
sanitized diagnostic remains opaque operator data. Its real control metadata,
layout, and live reprojection can be checked with
`dotnet run --project apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- --verify-startup-error`.

The connection window can test an authority before committing the profile.
`Test connection` validates the selected CA, endpoint-scoped credential,
wire-v1 protocol version, ready state, authority ownership, and effect-queue
counter consistency. The preflight does not import the CA, save the profile, or
write the credential; those side effects remain exclusive to `Connect`.

Once connected, the trust identity bar runs the same authenticated health check
and exposes current effect-queue pressure as `QUEUE active/capacity`. Operators
can refresh it without changing remote state. Saturation is shown explicitly,
uses an assertive accessibility announcement, and remains independent from
runtime mutation fences.

Every mutation confirmation also exposes its canonical Leselang equivalent.
Refresh and capability discovery show a fixed source preview; the deployment
preview updates only while all form fields are valid. `Copy Leselang` writes
that source to the clipboard without sending a request, so GUI intent can be
reviewed, versioned, or handed to a model before execution.

The remote desktop toolbar filters the local runtime projection by name, ID,
tag, or status. Input is bounded to 128 characters and debounced; `Ctrl+F` or
`Cmd+F` focuses it, Escape clears it, and no filter text is sent to the server
or written to cache. Run the deterministic projection check with
`dotnet run --project apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- --verify-remote-filter`.
At widths below 780 pixels, the identity, filter, and connection surfaces switch
to a compact multi-row layout without hiding origin, CA, credential provenance,
revision, or reconnect controls. Verify the breakpoint contract with
`dotnet run --project apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- --verify-remote-layout`.
Document remounts and incremental patches preserve keyboard focus by stable UI
node ID when the focused control still exists, including replacement of an
updated action control. A removed action clears the pending target rather than
transferring focus to another mutation control. The same probe verifies
`ui.activate` uses the native click route exactly once and that invalid or
unavailable targets cannot invoke the action, then verifies
`ui.navigate_focus` in next, previous, first, and last native directions, binds
each result to the actual stable destination, rejects missing, noninteractive,
unrealized, or unfocused starts without changing focus, never activates a
button, and verifies `ui.open_window`/`ui.close_window` across native close,
fresh-window reopen, reclose, duplicate-operation idempotency, and visible-state
observation. A closed adapter-owned top-level rematerializes native controls
from the same `UiDocument` and stable node IDs instead of reparenting stale
Avalonia controls. The probe also verifies
native hidden-state assertion and visible-target mismatch rejection,
native unfocused-state assertion and dispatcher-yielding unfocused wait with
external focus-loss transition and persistent focused timeout,
native selected/unselected mutation with idempotency, reversibility, zero-action,
and focus-retention guards, plus assertions and dispatcher-yielding selection
wait and mismatch timeout without implicit mutation, plus native
accessible-name wait, external automation-name transition, and persistent
accessible-name mismatch timeout, plus native accessible-description wait,
external HelpText transition, and persistent accessible-description mismatch
timeout. Verify all paths
against real Avalonia controls with
`dotnet run --project apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- --verify-focus-retention apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json`.

Run the named accessibility shelf across all real-control fixtures:

```bash
cargo run --quiet --bin gewyvern_validate -- leserpent-accessibility
```

It requires unique stable Automation IDs, complete Automation Names, explicit
labels on every action button, exact HelpText mapping, and a WCAG AA text
contrast floor of 4.5. The same managed assembly then runs six product probes
for Hub topology, the remote shell, daemon bootstrap, Gewyvern provisioning,
Gewyvern retirement, and daemon retirement. Each must emit exactly one strict
terminal marker. Evidence is retained under
`target/validation/leserpent-accessibility/` as a schema-v2 summary plus
separate fixture and product-probe logs. The current minimum contrast is 4.723;
the destructive button uses `#C44D2D` with white text instead of the previous
3.841-contrast color. This managed Release shelf restores the development lock
graph; `leserpent-aot` independently runs the same four control fixtures
against the native executable restored from the AOT lock graph. Both named
shelves remove their known summary, index, fixture, and probe evidence before a
run; output is written before exit-status validation so a failed run cannot
inherit a stale success index and still retains the failing transcript.

The smoke fixture mounts revision 3, then applies remove, update, move, and
insert operations directly to the mounted control tree. Each runtime card
exposes a read-only Inspect action and a separately protected Refresh action.
Unchanged and moved controls retain object identity, while a semantic candidate
and stable-ID index fence every visual commit. Its expected output includes `nodes=18`,
`operations=4`, `reused=1`, `virtualized=1`, `active_virtualized=1`,
`initial_unrealized_nodes=17`, `accessibility_controls=18`,
`accessibility_names=18`, `accessibility_actions=6`, `accessibility_help_texts=3`,
`minimum_contrast=4.723`, and `revision=4`. The low pre-mount reuse count
is intentional: only the root control exists while the patch is applied.

The bounded-history fixture proves compiled-binding materialization beyond the
first viewport:

```bash
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --no-build -- --verify-controls \
  apps/leserpent-avalonia/fixtures/renderer-workspace-conformance-v1.json
```

Its expected output includes `nodes=39`, `operations=3`,
`initial_unrealized_nodes=32`, `remaining_unrealized_nodes=12`, and
`revision=34`.

The bounded-log fixture exercises the typed sanitized-display projection and
the dedicated monospace log control:

```bash
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --no-build -- --verify-controls \
  apps/leserpent-avalonia/fixtures/renderer-log-conformance-v1.json
```

Its expected output includes `nodes=52`, `operations=3`,
`initial_unrealized_nodes=48`, `remaining_unrealized_nodes=26`, and
`revision=2`.

The debugger fixture models synchronous effect re-entry from `WaitingEffect`
to `Yielded`, including removal of its session-bound cancel action, without
exposing continuation tokens or local values:

```bash
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  --no-build -- --verify-controls \
  apps/leserpent-avalonia/fixtures/renderer-debugger-conformance-v1.json
```

Its expected output includes `nodes=46`, `operations=7`,
`initial_unrealized_nodes=40`, `remaining_unrealized_nodes=18`,
`initial_debugger_cancel_buttons=1`, `remaining_debugger_cancel_buttons=0`,
`initial_accessibility_actions=1`, `accessibility_valid=true`,
and `revision=2`.

Fleet columns now own the window viewport through an active
`VirtualizingStackPanel`; history sections receive a separate bounded 360px
viewport. This removes the outer `ScrollViewer` pattern that would otherwise
disable nested virtualization. The renderer eagerly constructs nothing below
an unrealized virtual item: its renderer-neutral subtree remains
fully patchable in the stable-ID model, and the container shell plus descendants
are created only when the compiled-bound item enters the viewport. Mobile
shells remain a later Gate 4 slice.

## Remote event mode

The desktop shell can consume the authenticated `leserpentd` WebSocket event
surface directly:

```bash
export LESERPENT_PRINCIPAL='operator-a' # optional audit identity
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- \
  --remote https://leserpent.example:9443 \
  --remote-ca /absolute/path/to/leserpent-ca.pem
```

`--remote` accepts an HTTPS origin only. The client derives `/v1/events`,
requires the `leserpent.events.v1` subprotocol, verifies both the explicit CA
and TLS hostname, and never accepts plaintext or redirect fallback. An optional
`--remote-cache ABSOLUTE_PATH` overrides the per-origin cache location. The
desktop identity strip displays the canonical origin, including a non-default
port, plus a short CA SHA-256 fingerprint; its tooltip and automation metadata
expose the complete fingerprint without exposing the CA path.

The desktop client first resolves the bearer token from the OS credential
store, keyed by the canonical HTTPS origin. Add it without placing the token in
shell history or process arguments:

```bash
# macOS: -w is deliberately last so security prompts for the value.
security add-generic-password -U \
  -s org.gewyvern.leserpent.remote \
  -a https://leserpent.example:9443 \
  -w

# Linux Secret Service: secret-tool reads the value from its prompt/stdin.
secret-tool store --label='Leserpent remote token' \
  service org.gewyvern.leserpent.remote \
  endpoint https://leserpent.example:9443
```

`LESERPENT_REMOTE_TOKEN` remains an explicit automation fallback when no
platform item exists. A present but malformed platform item fails closed rather
than silently selecting the environment. Tokens are bounded to 32-4096
non-whitespace characters and never enter snapshot cache or UI IR. The desktop
status bar always shows credential provenance without exposing the value:
Keychain, Secret Service, platform store, or a highlighted `ENV FALLBACK` badge.
The presentation contract can be checked without loading a token using
`dotnet run --project apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj -- --verify-credential-source`.

The cache atomically stores only the endpoint-redacted snapshot and matching
revision cursor. Cached data is visibly marked stale until the server confirms
the cursor; malformed, oversized, cross-origin, or symlinked cache state fails
closed. Disconnects immediately mark the mounted projection stale and retry
with capped exponential delay for at most eight attempts. After the bound is
exhausted, the status bar enables an explicit `Reconnect` action; `F5` invokes
the same read-only event-stream restart while retaining the revision cursor and
stale projection. It never retries a mutation. `resync_required` clears the
cursor before requesting a complete snapshot. Each runtime card exposes typed
`runtime.inspect` and `runtime.refresh` actions. Inspect opens one reusable
child window per runtime, with an eight-window safety bound. The child requests
`RuntimeInspect`, bounded `RuntimeHistory`, and bounded `RuntimeLogs` together
over the same authenticated `/v1/wire` transport and mounts a document only when
all three responses carry the same revision and runtime identity. Logs are
limited to 256 strictly ordered entries; raw messages are limited to 64 KiB,
control characters are normalized, and display text is UTF-8 safely capped at
768 bytes. Runtime endpoints exist only in the strict wire decode DTO and are
discarded before snapshot, history, logs, UI IR, cache, or automation state is
created. A newer live event revision reloads the matching open workspace.
Because log append does not advance the control-plane revision, each workspace
also exposes a persistent Reload button and `F5` shortcut. Malformed, torn, or
mismatched query state fails closed without retaining a partial document.
`Workspace Leselang` opens one reusable preview window containing the canonical
structured equivalent of that atomic query group: named `inspect`, `history`, and
`logs` branches inside `all`. Copying the source executes nothing. The .NET
formatter output is parsed and lowered by Rust in the cross-language parity shelf,
so GUI query equivalence is a language contract rather than display-only text.
`Live logs` is an explicit opt-in five-second refresh loop over the same atomic
Inspect/History/Logs query group. It permits only one in-flight group, pauses
without losing intent while the child window is inactive, resumes on activation,
and recovers from transient query failures with bounded 10-second and 20-second
backoff. A successful query restores the normal five-second interval; three
consecutive failures turn live refresh off and require explicit operator restart.
An operator-triggered `Reload` or newer-revision workspace query also clears a
pending backoff after it succeeds and reschedules the normal five-second poll.
Every admitted full workspace query first stops the outstanding live timer, and a
single-flight `Skipped` result is backoff-neutral rather than a false success.
`Pause live` never cancels unrelated window lifetime state or retries a mutation.
After a full snapshot, live refresh uses the last retained log sequence as a
bounded `after_sequence` cursor for up to 11 polls. The twelfth poll is always a
full resynchronization. A changed workspace revision or a full 256-entry
incremental batch triggers an immediate full fallback, and stale/non-advancing
incremental records fail closed. Manual `Reload` always requests a full snapshot.
Incremental merges retain only the newest 256 sanitized entries; the status line
states whether the successful refresh used an incremental or full snapshot.
`gewyvern_validate leserpent-benchmark` measures this path in .NET Release mode
against the full 256-entry compose, enforces p50 and allocation-ratio budgets,
and retains the exact same-host measurements with the Rust runtime/UI and binary
size evidence.
Every successful manual or live refresh compares the complete retained snapshots
locally and reports revision advance, added/expired/changed logs, new or updated
commands, and log-sequence reset. Initial and unchanged snapshots are explicit.
New entries, or retained entries whose level changes to `error` or `warning`, are
counted separately in the summary. New errors use the destructive assertive live
region, while new warnings use the prominent primary status. The initial snapshot
never re-alerts historical severity, and an unchanged refresh never repeats it.
Once raised, the highest severity remains visible across later refreshes until the
operator explicitly selects `Acknowledge`. Errors cannot be downgraded by a later
warning. Only a newly observed error uses assertive announcement; a retained error
uses polite updates. Acknowledgement clears only this local alert latch and never
changes the snapshot, filters, network state, or live-refresh request.
A runtime identity change or revision regression rejects the new snapshot, keeps
the previous document mounted, and stops live refresh rather than presenting
ambiguous chronology.
The local snapshot comparator independently rechecks the 32-entry history and
256-entry log bounds, unique command identities, strictly increasing log sequence,
and the closed log-level set. This fail-closed layer remains valid even when a
future snapshot producer does not pass through the current HTTP client codec.
Each workspace also provides a local-only log search and strict level selector.
The query is control-character sanitized and capped at 128 characters, operates
only on the retained sanitized display text, and never performs a network request
or changes the revision-consistent snapshot. `Ctrl+F` or `Cmd+F` focuses search,
`Escape` clears it, and an accessible live summary reports shown versus total
entries. Empty filtered results remain distinct from an actually empty log.
History rows include their bounded command ID so an applied revision remains
traceable to its originating operation. `Copy diagnostics` explicitly exports a
deterministic `leserpent.workspace-diagnostic/v1` snapshot containing runtime
identity, revision, command history, current filter, and only the currently
visible sanitized logs. The export is capped at 512 KiB, which covers a fully
populated 256-entry snapshot after worst-case string escaping, contains no structured
transport endpoint or principal, performs no request or command, and warns the
operator to review clipboard data before sharing it. `Save diagnostics` reuses
the same bounded bytes and opens the platform save panel with a sanitized runtime
filename and explicit overwrite confirmation. Cancellation is non-error; an
unwritable or non-replaceable destination fails closed without disclosing its path
in the UI status.
Runtime and capability refresh are blocked while state is stale, require
an explicit confirmation dialog, carries the displayed runtime
revision for optimistic concurrency, and is never retried automatically after
an ambiguous network failure. Refresh controls remain disabled during
confirmation and transport. A successful runtime refresh stays fenced until its
command revision appears on the event stream. Capability discovery remains
fenced beyond the command revision until a later observed capability projection
arrives, preventing a second command from invalidating the in-flight
observation. An unknown outcome stays fenced until a later full runtime snapshot
resolves it; revision heartbeats cannot release the fence. For capability
discovery, a snapshot carrying a newer revision but the old capability posture
remains ambiguous and blocked. New projections carry
`capabilities_observed_for_revision`, so identical discovery results still
resolve the exact command without content comparison; legacy projections omit
the field and retain the conservative behavior. Disabled reasons are exposed through
the tooltip and automation help text. Operation progress and outcomes use a
separate persistent, dismissible live-region banner, so connection heartbeats
cannot overwrite them. Confirmation dialogs focus Cancel by default and Escape
always cancels. The response projection and cache omit runtime endpoints.
Mobile-specific secure storage lifecycle remains a Gate 6 requirement.

Run the transport-independent client contract check with:

```bash
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.RemoteConformance/Leserpent.RemoteConformance.csproj
```

It checks strict Rust event decoding, monotonic revisions, stale transitions,
the reconnect bound and cursor-preserving manual resume, resync cursor reset,
malformed-cache rejection, per-origin cache binding, atomic workspace query
composition, runtime/log identity, bounded sanitized logs, and endpoint omission
without requiring a UI or network service.
Workspace filtering, diagnostic encoding, refresh/backoff planning, snapshot
comparison, and severity retention are public, renderer-independent policies in
`Leserpent.RemoteClient`; Avalonia owns only their native controls. MobileCore
references the same library and MobileConformance executes the same policy
contracts, so mobile presentation does not need to copy desktop behavior.
Fleet and runtime-workspace `UiDocument` projection now live beside those
policies in `Leserpent.RemoteClient` and depend only on `RendererCore`.
Avalonia renders the resulting document but no longer owns its filtering,
capability, action, form, endpoint-isolation, or empty-state semantics.
Mutation revision and unknown-outcome observation fences are likewise owned by
`Leserpent.RemoteClient`. The window only presents their pending reason;
heartbeats cannot release a fence, and capability mutations require a matching
later capability observation before another remote change is enabled.
The complete lifecycle is now owned by `RemoteMutationCoordinator`, not just
its fence predicates. It admits one identity-bound operation, revalidates the
runtime revision and deployment capability after confirmation, captures the
authoritative snapshot generation before transport, and transitions success,
known rejection, cancellation, or unknown outcome atomically. A cached startup
followed only by heartbeat remains non-authoritative and cannot enable mutation
or Inspect. Timeout, network failure, unexpected confirmed-operation failure,
and malformed success responses all retain an observation fence because the
daemon may already have applied the command. Avalonia owns only dialogs,
authenticated transport invocation, and operator-facing status text.
Authority-health query lifecycle now follows the same boundary through
`RemoteAuthorityHealthCoordinator`. It owns one joined refresh, monotonic
generation state, cancellation restoration, bounded failure classification,
and a terminal stop fence that rejects late loader completion. Shared snapshots
carry the label, accessible name, saturation, attention, and refresh-admission
semantics used by desktop or mobile. Avalonia no longer owns `healthInFlight`,
decodes health exceptions, or constructs the health presentation; it only maps
the shared state to native color, live-region, and button properties.
Action availability is also computed in RemoteClient. Avalonia applies the
returned mutation and inspection booleans plus their bounded reason strings to
controls and workspace windows; it does not infer permissions from button or
connection visuals.
Both existing and newly opened workspace windows receive availability only
through this policy; no live/idle shortcut may overwrite an unresolved fence.
Authority health and queue-saturation presentation also come from RemoteClient,
leaving Avalonia responsible only for color and live-region behavior.
Each daemon window also owns one native Orchestra workspace. It queries the
Rust `/v1/wire` authority for revision-fenced plans, durable runs, and per-run
events. Automatic plans execute through Rust `CommandPlan` effects; guided plans
remain review-only. Cancellation is explicitly confirmed and succeeds only
while work is still queued, retry creates a new lineage-bound attempt, and
runtime-scoped cleanup is blocked while a retained run is active. The workspace
never exposes the endpoint or bearer token, rejects unknown response fields and
mismatched runtime/run/command identities, and cancels stale plan or event loads
when selection changes. Run `--verify-orchestra-client` for the strict wire contract and
`--verify-remote-shell-controls` for all eight built-in locale, accessibility,
compact/wide layout, and destructive-confirmation probes without network I/O.
The debugger workspace also exposes **Run live**. It starts a bounded
daemon-owned Rust VM, applies each typed presentation atom to the current native
daemon window, and returns only an effect-, revision-, principal-, capability-,
and node-bound outcome. Source, locals, continuation images, endpoint, and bearer
credentials never enter the acknowledgement. A run is capped at 64 effects and
adapter rejection becomes visible terminal failure. Use
`--verify-remote-shell-controls` for the native product workflow and
`Leserpent.RemoteConformance` for the strict request/response codec.
The daemon topology toolbar also exposes `Register existing runtime`, while each
runtime workspace exposes `Edit registration`. These controls are separate from
SSH provisioning: they carry only runtime ID, display name, endpoints, and three
optional tags. `RemoteRegistrationClient` inspects authority-owned metadata,
submits a side-effect-free `dry_run`, verifies the returned runtime and domain
event, and reuses the reviewed command identity for explicit confirmation.
Update plans retain the inspected runtime revision as `expected_revision`; any
field edit discards the old plan before submission. Run
`--verify-registration-client` for the strict source-generated wire codec and
`--verify-remote-shell-controls` for the 16 localized registration layouts and
the complete review/confirmation/apply state-machine probe.
The semantic workspace projection can be checked separately with
`--verify-remote-workspace` on the Avalonia project; use
`--verify-workspace-diagnostics` for local search, level, command identity,
bounded explicit diagnostic export, live-refresh state, severity signaling, and
empty-state contracts. The same probe verifies bounded snapshot delta summaries,
initial-severity re-alert suppression, explicit severity acknowledgement and
non-downgrade, hybrid cursor/full live-log refresh, independent snapshot
chronology and bound fences, and revision-regression rejection.
The earlier `--verify-workspace-log-filter` spelling remains compatible. Against an authorized
live server, append `--connect HTTPS_ORIGIN CA_PATH CACHE_PATH --inspect
RUNTIME_ID` to verify the complete authenticated Inspect/History/Logs path, or
use `--refresh-capabilities RUNTIME_ID` to verify the typed capability mutation.

Authenticated runtime workspaces expose `Deploy pipeline` only after the strict
capability projection advertises authenticated deployment. The form bounds the
pipeline kind and optional target, repeats runtime/revision context before
confirmation, and submits `runtime_deploy` under the separate `runtime.deploy`
capability. Request identity, principal, and confirmation are not editable.
Run the Avalonia project with `--verify-deployment-contract` to check the
source-generated JSON shape, null omission, and fail-closed input validation.
Run it with `--verify-parameterized-form` to verify the renderer-neutral form
description, typed `submit` event, field whitelist, and input constraints.

`gewyvern_validate leserpent-parity-recovery` runs this check together with an
ignored-by-default integration test that connects the .NET client to a real
Rust TLS/WebSocket authority, applies confirmed HTTPS runtime and capability
refreshes, executes the discovery adapter against a fixed loopback capability
service, and waits for the command and observation revisions on the event
stream. The same authority is then queried
through authenticated Inspect, History, and Logs calls; the proof requires
revision 4, an observed `1.2.0` capability projection, two bounded history
entries, one sanitized log entry, and endpoint-free
stdout plus cache state. macOS arm64 and physical Linux
x86_64 retain matching eleven-suite, 134-test, 79-invariant evidence for the
current vertical contract.

## Native AOT

The preferred project-level proof entry is native Rust orchestration:

```bash
cargo run --quiet --bin gewyvern_validate -- leserpent-aot
```

It detects the supported host RID, performs the locked restore and no-restore
publish, validates the native executable signature and bounded package, runs
all four control fixtures plus the 62-atom presentation automation
fixture, and retains machine-readable evidence under
`target/validation/leserpent-aot/`. The lower-level commands below remain useful
for packaging diagnostics.

For routine macOS arm64 packaging and local installation, use the native
workspace workflow instead of assembling the stages manually:

```bash
cargo dev package desktop
cargo dev deploy desktop --launch
```

It restores and publishes the locked NativeAOT graph, builds the Rust bundler,
installer, and `leserpentd/native-ssh` in one cached release batch, builds
the [standalone Lese evaluator](../leserpent-lese/README.md) from its own lock, atomically
replaces the artifact, applies a local ad-hoc signature, verifies that signature
strictly, and installs through the existing content-addressed rollback store.
Supplying `--identity 'Developer ID Application: ...'` together with
`--notary-profile PROFILE` switches the same pending-bundle workflow to strict
release preflight, inside-out Developer ID signing, notarization, stapling, and
Gatekeeper verification. Only a fully successful bundle replaces the existing
artifact.

The NativeAOT and accessibility proof commands assign separate .NET
`--artifacts-path` roots under their evidence directories. They can therefore
run concurrently without sharing project `obj`, reference assemblies, or PDBs;
successful runs remove those intermediate trees while retaining logs and final
evidence.

The desktop shell has a checked NativeAOT profile. Restore the complete locked
RID graph first, then publish for the current host RID without another restore.
Do not cross-compile platform UI dependencies:

The project deliberately keeps separate lock graphs: ordinary desktop builds
use `packages.development.lock.json`, while `PublishAot=true` selects
`packages.lock.json` with the pinned IL compiler, linker, and RID packs. This
prevents a normal IDE or probe restore from rewriting the release graph.

For normal development, `cargo dev check --scope desktop` and
`cargo dev build --scope desktop` select only the current macOS arm64 or Linux
x64 runtime's native assets. This avoids copying the full cross-platform Skia
and HarfBuzz runtime tree into every development output. The checked portable
restore graph remains shared across hosts. To use the same compact output
directly with .NET, add `-p:LeserpentUseHostRuntime=true` to `dotnet build`;
explicit runtime selections take precedence.

```bash
RID=osx-arm64 # or linux-x64

dotnet restore \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  -p:PublishProfile=NativeAot -p:PublishAot=true --locked-mode

dotnet publish \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  -p:PublishProfile=NativeAot -r "$RID" --no-restore \
  -o "artifacts/leserpent-avalonia/$RID"
```

On macOS, turn that flat NativeAOT output into a Finder/Dock application with
the native Rust bundler:

```bash
cargo build --release -p leserpentd --features native-ssh
cargo run --bin gewyvern_leserpent_bundle -- \
  --publish-dir artifacts/leserpent-avalonia/osx-arm64 \
  --daemon target/release/leserpentd \
  --silvortex-issuer https://id.example.invalid/ \
  --output artifacts/leserpent-avalonia/Leserpent.app
```

For manual builds, include the executable arm64 `leserpent-lese` in the
flat publish directory before bundling to enable Hub rule checks. The
standard `cargo dev package desktop` workflow does this automatically.

The bundler emits a deterministic `Contents/MacOS`, `Contents/Resources`, and
`Info.plist` layout with bundle identifier `org.gewyvern.leserpent`. It requires
and embeds the native Rust `leserpentd` beside the Avalonia executable, copies
native `.dylib` dependencies, omits `.pdb` and `.dSYM`, rejects symlinks,
unknown files, and non-arm64 payloads, and refuses to replace an existing
bundle. `--silvortex-issuer` accepts only a canonical HTTPS origin ending in
`/`, writes no credential, and may be omitted to keep the optional account
feature disabled. The release preflight and NativeAOT client independently
revalidate this public plist value, while account-proof v2 hashes the same
plist read that supplied the configuration. The official path omits
`--version`, so
both bundle version fields
inherit the root Rust workspace release automatically; downstream packagers
may still override that value explicitly. `leserpent-icon.icns` is generated
from the checked Leserpent artwork.

Install, inspect, or explicitly roll back a user-local version without shell
copy wrappers:

```bash
cargo run --bin gewyvern_leserpent_install -- install \
  --app artifacts/leserpent-avalonia/Leserpent.app
cargo run --bin gewyvern_leserpent_install -- status
cargo run --bin gewyvern_leserpent_install -- rollback
```

The stable launcher is `~/Applications/Leserpent.app`; versioned bundles live
under `~/Library/Application Support/Leserpent/Installer`. The native Rust
installer preserves application data outside that directory, rejects unmanaged
or escaping links, and keeps at least two releases so rollback remains
available. Use absolute `--root` and `--launcher` overrides for an isolated
packaging proof. Local ad-hoc signing can prove copy integrity and launch, but it
does not satisfy the Developer ID or notarization gate.

The product uses a native macOS application menu, explicit Quit, and Dock
reopen behavior; verify its code-only contract with
`--verify-desktop-lifecycle`. Developer ID signing and Apple notarization are
separate release steps and are not implied by local ad-hoc signing.

No-argument desktop startup creates an app-private loopback TLS identity and an
ephemeral local-process credential, starts the bundled Rust `leserpentd`, and
exposes that authority as the Local Orchestra branch through the same remote
client used for saved daemon profiles. Managed CA pruning retains the complete
active remote catalog plus the local authority instead of treating trust as a
single global slot. Startup scans only the bounded `9443..9503` product range;
if another supervisor claims a probed port first, it retries the next port, but
it never classifies an ordinary daemon startup fault as port contention.
The supervisor sends SIGTERM first so Rust releases its journal lease, then uses
a bounded forced-shutdown fallback. Verify the complete start, health,
credential-free language-pack download/install/remove roundtrip, shutdown, and
immediate-restart path with:

```bash
cargo build -p leserpentd --features native-ssh
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  -- --verify-local-orchestra target/debug/leserpentd
dotnet run --project \
  apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj \
  -- --verify-saved-daemon-language-pack target/debug/leserpentd
```

The 2026-08-24 packaged macOS arm64 and physical Linux x86_64 NativeAOT
campaigns retain both the Local Orchestra and persisted saved-daemon paths. The
saved path reloads the production connection catalog, requires exactly one
selected managed CA, rejects a decoy CA, sends no bearer/admin header, and
preserves its catalog and CA inputs. The Linux remote gate validates the bounded
regular-file shelf again on the invoking host, recomputes both native payload
and current language-asset hashes, requires the 18 local plus 10 saved-daemon
verifier assertions, and rejects synchronized credentials or private keys. The retained
fixtures live at
`docs/fixtures/leserpent_language_pack_local_orchestra_native_aot_{macos_arm64,linux_x86_64}_20260824.json`.

Daemon resolution fails closed to the executable beside the app; development
overrides must name an explicit regular executable and never fall back to
`PATH`. The child receives a cleared environment containing only its ephemeral
bearer token. TLS files are atomically created as `0600` inside a non-symlink
`0700` state directory, and exported private-key buffers are zeroed after use.

The preferred formal release command is:

```bash
xcrun notarytool store-credentials leserpent-notary

cargo dev package desktop \
  --identity 'Developer ID Application: ORGANIZATION (TEAMID)' \
  --notary-profile leserpent-notary
```

The native release gate signs nested dylibs before the application, requires a
`Developer ID Application:` identity, enables Hardened Runtime and a secure
timestamp, and rejects symlinks or another bundle identity. Its lower-level
commands remain available for diagnostics:

```bash
cargo run --bin gewyvern_leserpent_release -- preflight \
  --app artifacts/leserpent-avalonia/Leserpent.app \
  --keychain-profile leserpent-notary \
  --require-ready

cargo run --bin gewyvern_leserpent_release -- sign \
  --app artifacts/leserpent-avalonia/Leserpent.app \
  --identity 'Developer ID Application: ORGANIZATION (TEAMID)'
```

`preflight` emits machine-readable readiness JSON by default and never reads
plaintext credentials. After storing the notary profile, pass
`--keychain-profile leserpent-notary` so it can validate the profile through
`notarytool history`.
Use `--require-ready` in a release mutation path so blocked readiness exits
nonzero before signing.
The retained macOS host evidence has every required Apple tool but no Developer
ID Application identity and no requested notary profile, so it correctly
reports `release_ready=false` rather than claiming an Apple-backed release.

Store notarization credentials through the interactive Keychain prompt; never
put an Apple ID password in a command, environment variable, or repository:

```bash
xcrun notarytool store-credentials leserpent-notary

cargo run --bin gewyvern_leserpent_release -- notarize \
  --app artifacts/leserpent-avalonia/Leserpent.app \
  --keychain-profile leserpent-notary

cargo run --bin gewyvern_leserpent_release -- verify \
  --app artifacts/leserpent-avalonia/Leserpent.app
```

Notarization creates a temporary `ditto --keepParent` ZIP, waits for an
explicit `Accepted` response, removes the archive, staples and validates the
ticket, and finishes with a Gatekeeper assessment. `verify --allow-adhoc`
exists only for local Hardened Runtime structure tests and skips Developer ID
and Gatekeeper claims. Because ad-hoc code has no Team ID, a separately signed
Hardened Runtime executable and its native libraries cannot satisfy macOS
library validation; this mode therefore reports `runtime_launch=false`. Use the
ordinary ad-hoc bundle for local Finder/UI testing, and a single Developer ID
identity for every nested library plus the app in release testing.

Normal no-argument startup and release verification share one
`DesktopProductStartup` composition boundary. The packaged proof accepts only a
profile under the current user's isolated temporary directory, requires a high
loopback port and a CA under the same temporary root, refuses an existing
credential, writes a generated one-time token to the real platform Keychain,
resolves the saved profile, and deletes the item in `finally` without printing
or persisting the token. Run the packaged executable with
`--verify-packaged-profile-startup TEMP_PROFILE`; success emits
`saved_profile=true`, `platform_keychain=true`, and `credential_cleaned=true`.
Connection management uses this same product composition boundary: switching
is fail-safe against setup errors, while forgetting is endpoint-scoped and
stale-profile fenced.

The checked RID set is currently `osx-arm64;linux-x64`. NativeAOT runtime,
compiler, linker, targeting, and app-host packs are fixed to one patch version
in the project so hosts with different .NET SDK patches consume the same lock.
macOS and Linux are the supported native desktop targets for this cycle.
Android is the next native client target; iOS follows after Android parity.
Windows native desktop is intentionally deferred, with the authenticated Web
console serving Windows operators instead.

Run the published executable through the same control smoke fixture:

```bash
artifacts/leserpent-avalonia/osx-arm64/Leserpent.Avalonia \
  --verify-controls \
  apps/leserpent-avalonia/fixtures/renderer-debugger-conformance-v1.json
```

The macOS arm64 proof produces native arm64 Mach-O Avalonia and `leserpentd`
executables. Its `.app` contains both executables, the native libraries, a valid
plist, and the native icon; the daemon payload is mandatory rather than an
optional discovery result. The Ubuntu x86_64 physical-host
proof produces a five-file, approximately 76 MiB directory and a stripped PIE
ELF; all four control fixtures pass under Xvfb. The debugger fixture records one
realized cancel button before re-entry and zero afterward on both hosts. Other
desktop RIDs must publish and execute this smoke on their own operating system
before they are considered proven.

The retained 2026-08-09 Linux x86_64 presentation proof extends that boundary
to the complete 54-atom profile set. A locked dual-RID restore published a
29,764,192-byte stripped PIE NativeAOT executable, then a physical Ubuntu host
ran the real Avalonia window lifecycle under Xvfb, including child-count
assertion, external-patch waiting, timeout, focus navigation, and virtualization
preservation. The secret-free machine-readable result is retained at
`docs/fixtures/leserpent_avalonia_presentation_native_aot_linux_x86_64_20260809.json`.

The later 2026-08-09 activation proof extends the same physical-host boundary
to all 55 atoms. The current `linux-x64` shelf published a 29,768,304-byte
stripped PIE, passed the four independent control fixtures, then ran the
presentation fixture under Xvfb. It proves that `ui.activate` raises exactly
one native click and that unavailable, hidden, non-action, and missing targets
cannot invoke the action. The retained result is
`docs/fixtures/leserpent_avalonia_activation_native_aot_linux_x86_64_20260809.json`.

The final 2026-08-09 window-reopen proof closes the remaining native lifecycle
gap on the same physical host. A 29,780,640-byte stripped `linux-x64`
NativeAOT executable completes open, close, reopen, and reclose through visible
Avalonia window state, keeps duplicate open/close operations idempotent, and
re-materializes fresh native controls from the same validated semantic document
instead of reparenting controls owned by the closed top-level. The retained
result is
`docs/fixtures/leserpent_avalonia_window_reopen_native_aot_linux_x86_64_20260809.json`.

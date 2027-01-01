# Leserpent Lese rules, visits and desktop actions

This Rust host embeds the independent, MIT-licensed LeseLang VM.
The current Gewyvern checkout pins the
[LeseLang 0.5.3 source](https://github.com/Team-silvortex/leselang/tree/4bf946f7304e55247e1cd7b174502834cfd5a697).
Its own Cargo workspace and [lock](Cargo.lock) keep the standalone VM out of
the product's compatibility graph while sharing the same language revision.
The private host package version is not the VM version. No sibling checkout, Node, sign-in
or running service is required. The legacy daemon VM does not execute these
rules. No automatic fallback interprets them as another language profile.

## Desktop actions

**Desktop session since 2.9.9.** This is an opt-in local desktop session, not
an extension of the read-only card editor, evidence reader or model harness.
Build this workspace as below and put the matching `leserpent-lese` helper
beside the [Avalonia executable](../leserpent-avalonia/README.md).

The [source inventory](../../docs/leserpent-gui-function-chains.md#lese-action-parity)
maps **83/83 audited desktop actions** (including **46/46 review actions**).
The separate [product inventory](../../docs/leserpent-product-lese.md) maps
**26/26** operation families. Its 17 additional calls are planned by
`leserpentd` and offered by native windows under `profile: "product"`.
They do not expand the 83-action desktop grammar or authorize unattended
changes. The two totals overlap.
The December 30, 2026 native runs covered 45 bindings, including 19 review
actions. They predate the eight [protocol review calls](#protocol-review).
The [January 1 baseline](../../project/status/evidence/leserpent_protocol_review_20270101.json)
and [0.5.3 rerun](../../project/status/evidence/leserpent_leselang_053_20270101.json)
exercised the then-current 53 in local macOS builds, including protocol review.
The [subsequent macOS arm64 window runs](../../project/status/evidence/leserpent_desktop_coverage_20270101.json)
also exercised the **30 additional bindings**. Across the 83 distinct actions
in each run, 77 were applied, five were requests only, and the empty key
dialog was cancelled. Opening a manual form does not submit it. These local
builds used fixtures, not real accounts, service responses or a paid model.
They do not establish which version is installed on a user's machine.

1. Start the desktop executable with `--verify-desktop-lese --stdio` to try a
   disposable Hub with one blue local row and one green remote row on
   separate offline feeds. Only this verifier prints a sample
   JSON pack path on stderr. No service, personal preferences or login are
   used. The sample download uses `demo-b` and `pt-BR`.
2. Read the initial JSON line (`status: ready`) from stdout. Use its exact
   `next_request_id` as the `request_id` in the next line. For example,
   replacing the placeholder:

   ```json
   {"schema_version":1,"request_id":"<next_request_id>","source":"fn main() = hub.open_tutorial()"}
   ```

3. Wait for `status: applied`, `window: tutorial`, `step: 1`. Use the **new**
   ID with source `fn main() = tutorial.next()`. Check `step: 2`. Send
   `fn main() = tutorial.close()` with the next ID to return to the Hub.
   Close stdin to finish the verifier.

For actual work, start **the desktop executable** with `--desktop-lese`.
This opens the normal Hub, including its normal services, preferences and
configured sources. Treat the process controlling stdin as the operator.
There is no network listener. EOF retires the channel, not the ordinary
desktop. Reopening a closed Hub does not inherit control.

| Window | Single Lese call after `fn main() =` |
| --- | --- |
| Hub navigation | `hub.open_tutorial()`, `hub.open_language()`, `hub.open_review()`, `hub.advanced()` (toggle) |
| Hub filter | `hub.filter_focus()`, `hub.filter_set(text: "green")`, `hub.filter_clear()` |
| Visible Hub card | `hub.open_rule(card: "<card>")`, `hub.open_daemon(card: "<card>")`, `hub.manage(card: "<card>")` |
| Visible runtime row | `hub.open_runtime(row: "<row>")` |
| Open a manual form | `hub.add_daemon()`, `hub.deploy_daemon()`; with Advanced expanded: `hub.retire_daemon()`, `hub.provision_runtime()`, `hub.retire_runtime()` |
| Request refresh | `hub.refresh()` (exactly one visible card), `hub.refresh_all()` |
| Close Hub (empty filter) | `hub.request_close()` |
| Current account button | `account.request_sign_in()`, `account.request_cancel_sign_in()`, `account.request_sign_out()` |
| Card rule editor | `rule.edit(source: "fn main() = true")`, `rule.run()`, `rule.reset()`, `rule.close()` |
| Tutorial | `tutorial.select(step: 3)`, `tutorial.previous()`, `tutorial.next()` (finishes on step 6), `tutorial.close()` |
| Language choice | `language.select(preference: "zh-CN")`, `language.apply()`, `language.cancel()` |
| Language packs | `language.pack_source(source: "demo-b")`, `language.pack_download()`, `language.pack_install()`, `language.pack_remove()` |

Select an ID from the current `pack_sources`, never a URL. Install opens
the system picker; the script cannot provide a path. Download, install and
remove affect the pack store immediately. For example, after installing the
sample, `installed: true` and `selected: "pt-BR"` can coexist with
`preference: "en"`. Apply saves the new language. Cancel discards only the
pending choice. Opening the review window stops Hub actions while the modal
dialog is up. Only the [review calls](#saved-review) apply there.

**Consent.** The catalog marks ten `request_*` calls with
`requires_human_confirmation: true`. Each asks once in a desktop dialog
that Lese cannot answer. Declining returns `cancelled`; acceptance does
not bypass a changed view, account or control. Only the displayed account
action is eligible. For account and refresh calls, `requested` confirms
dispatch, not a completed sign-in, sign-out, cancellation or fresh data.
For the five forms, `destination.kind: "manual-wizard"` and `state: "open"`
confirm navigation only. The channel is `blocked` while the person uses the form.

**Try a card check.** Start in the sample Hub. Send each of these as a
separate program with the latest request ID. Substitute the handle from
the **preceding** receipt, not a name, an index or a saved ID.

1. `fn main() = hub.filter_set(text: "green")` leaves one visible card.
   Read its `cards[0].card`. If several cards match, narrow the filter or
   ask which one to use. Do not guess from an earlier position.
2. `fn main() = hub.open_rule(card: "<card>")` opens that card's editor.
   Check `destination.target`, `window: "rule"`, `rule.bound` and `rule.example`.
3. `fn main() = rule.run()` checks the example. In the sample, expect
   `rule.result: "passed"` and `rule.observations: 2`. An `applied` action
   means **the check ran**, not that the predicate passed.
4. `fn main() = rule.edit(source: "fn main() = true")` replaces the draft
   without running it. A separate `rule.run()` reports `no_reads`: a constant
   cannot substitute for the card observation. The draft is still subject
   to the [read-only card policy](#hub-card-rules). Editing clears the old
   result, an empty draft disables Run, and `rule.reset()` restores the
   example. Close with `rule.close()`.

Each Hub reply offers fresh opaque card and row handles (`c` or `r` plus
32 lowercase hex digits). `rows` belongs to that card; `can_manage` is
false for the local card. Only usable rows in the current preview are
offered. Replacing the selected snapshot retires its offer even at the
same revision. A refresh on another card does not. The receipt does not
include addresses, runtime IDs, filter text or rule source.

**Opening is not operating.** A normal Hub launch can start its configured
local service or use a saved connection, just like a user click. Check
`destination.kind` (`rule`, `connection`, `daemon` or `runtime`) and
`destination.target` against the handle you sent. The echo is not a new
handle. A session may still be waiting for a snapshot: `pending` is not an
open workspace. Read the desktop again **without repeating the click**:

```json
{"schema_version":1,"request_id":"<next_request_id>","observe":true}
```

This desktop-only request takes no source, rotates the request ID and
returns `observed` for the current ID. The Hub reports the request, not
its completion. A matching `destination.state: "open"`
confirms the window only, not successful data loading. A missing destination
does not confirm completion. A stale or stopped session drops its pending
launches; reconnecting does not resume them. A window opened manually after
reconnection is not the original destination, even for the same row.
Of these card destinations, only the rule editor accepts ordinary desktop
commands. A connection, session or workspace leaves that profile `blocked`.
The [product profile](../../docs/leserpent-product-lese.md#try-a-read-without-a-daemon)
can separately offer a small set of actions for the daemon opened on this
channel. Use `profile: "product"` and `observe: true`, and check the returned
`product`. Never reuse a Hub row as a product row.

The Rust helper's `--desktop-catalog` describes parameters and limits.
`desktop-plan-v1` accepts only `schema_version`, `request_id` and `source`.
For a standalone dry run, generate an ID of 32 lowercase hex digits. The VM
compiles one direct literal call. A `planned` result **never changes
a control**. Only the desktop checks the original window, current view
and available control before dispatch. Requests are at most 8192 bytes,
source at most 1024 UTF-8 bytes (including the escaped draft and outer
call), filters at most 128 UTF-16 code units.
Send one JSON line at a time; do not pipeline or replay a previous ID.

Check the returned `request_id`, action, status and current view, not just
the exit code. A reply to an old ID echoes that ID, not the currently offered
one. Invalid envelopes without a trustworthy ID use the empty string.

- `stale`: an offer is no longer current, even after opening and closing
  another window or changing a choice back. Re-read the view and decide again.
- `superseded`: the view changed during confirmation or before readback.
  Another window opening and closing during a review or rule check is
  enough. A result can still exist in the original window. Observe it
  when that window is unambiguous again; do not replay the action.
- `disabled` is not completion. `window: "blocked"` includes an unsupported modal or two
  competing child windows. The operator must first resolve the conflict.
  A blocked receipt keeps the Hub totals and any destination, but offers no
  cards, tutorial step, language draft, rule or review. `filter_focused` describes
  logical focus on the Hub route only, not macOS foreground ownership.
- `cancelled` includes dismissing the picker. A missing receipt or `unknown`
  requires reconciling the visible result before considering another action.
  The desktop does not retry.

Run `--verify-desktop-lese` without `--stdio` for the repeatable native
window check. It uses the same VM and controls, with an already selected
pack stream and a local sample catalog instead of a real provider.

### Saved Review

Open with `fn main() = hub.open_review()`. Wait for `window: "review"`
and inspect `review.disabled_reason`, `busy` and `owner`. Comparisons and
checks require **saved files**. Source selection, checkpoints and the
planner have separate guards. Lese cannot close the review window.
An attached saved session reports `remembered`. A later conflicting save
reports `conflict`, while an unavailable store reports `unavailable`.
Neither failure means the work was saved. A reason of `null` is not an
exclusive grant: also check the owner, busy flag and the specific control.

**Source selection.** When `review.sources` is offered, use
`fn main() = review.live(value: "off")` for saved files. In `"on"` mode,
`review.select_daemon(side: "A", value: "<daemon>")` and
`review.select_instance(side: "B", value: "<instance>")` change selectors
only. Either takes `"A"` or `"B"`. Use the matching `review.sources.a` or
`.b` list (`daemons.handles` or `instances.handles`). Each visible selector
offers at most 128 opaque handles (`d` or `i` plus 32 lowercase hex digits).
`total` may be larger. Handles belong to one reply, side and selector;
read a fresh list after every choice. Never send a name, ID or index.

**Checkpoints.** `review.restart()` toggles the progress panel. When open,
check `review.progress.can_save`, `can_restore` or `can_forget` before
`review.request_save()`, `review.request_restore()` or `review.request_forget()`.
When local progress is configured for a saved-file review, the optional
`review.checkpoint` reports **this window's last observation**, not the
current contents of another window or a grant to write:

- `empty`, `available` or `forgotten` describe the slot. Only the person
  can choose to remember, restore or forget a review.
- `checking`, `restoring`, `saving` and `forgetting` are in progress.
  Wait for a fresh observation; a busy form alone is not a storage error.
- `restored` means inputs only. `draft` and `incomplete` are local edits.
  Even when an earlier save is still busy, the new edit is not yet saved.
- `saved` confirms a local checkpoint, not a verification. Inspect
  `current`, `work` and `full_receipt` separately.
- `conflict` or `unavailable` stops saving here. `invalid` and
  `requires_session` mean the stored selection could not be restored.

Restoring a connected selection can return `applied` with
`disabled_reason: "connected"` instead of a saved checkpoint. This selects
both sources in the current Hub without reading them. If either is absent,
the original inputs stay in place. Once attached, the connected session
stays under manual control.

An old offer cannot cross a restore, forget or window change. When the
route is `blocked`, there is no review payload. Observe again after the
person returns to one window; do not replay the old action.

The review reader also needs the matching `leserpentd` executable next to
the desktop; it reads the files locally without starting a service.

| Purpose | One call per offer, after `fn main() =` |
| --- | --- |
| Choose the inputs | `review.pick_file(side: "A")`, `review.clear_file(side: "B")` |
| Set or remove the cutoff | `review.since(value: "1797163200135")`, `review.since(value: "")` |
| Optional rule | `review.pick_rule()`, `review.clear_rule()` |
| Optional record checks | `review.verify_records(mode: "on")` or `"off"`, `review.pick_record(side: "A")`, `review.clear_record(side: "A")` |
| Identify a record | `review.alias(side: "A", value: "east/dns")`, `review.revision(side: "A", value: "7")` |
| Compare and check | `review.compare()`, `review.compare_verify()`, `review.run()`, `review.continue()` |
| Toggle explanations or the preceding answer | `review.why()`, `review.previous()` |
| Clear the expanded preceding answer | `review.clear_previous()` when `review.progress.can_clear_previous` |
| Pause, return and continue, or return without running | `review.take_over()`, `review.hand_back()`, `review.end_takeover()` |

Each side is `"A"` or `"B"`. In this table only alias and revision take two named
literal arguments. An alias has two slash-separated parts, each 1–96 ASCII
letters, digits, underscores, dots or hyphens, starting with a letter or
digit. A revision is a positive decimal u64 string without leading zeros.
The cutoff accepts canonical Unix milliseconds (0–253402300799999), UTC
`yyyy-MM-dd HH:mm:ss[.fff][ UTC]` or an empty string. The reply normalizes
it to `since_ms`. Pickers wait for the person to choose or cancel; a script
cannot send a path. The readback does not echo paths, aliases or file contents.

**Try a handoff.** Use the [example files](../../docs/examples/) in the
disposable Hub. Keep using the newest `next_request_id` for every request.

1. Pick `dns-saved-a.json` and `dns-saved-b.json` for A and B. Optionally
   turn on record checks, pick `dns-binding-a.json` and `dns-binding-b.json`
   and set A to `east/dns` / `7`, B to `west/dns` / `11`. Choose
   `dns-overlap.lese` as the rule and set the cutoff to `1797163200135`.
2. `review.compare_verify()` reads and verifies. Expect `review.full_receipt`,
   `review.current.rule: "passed"` and a reported overlap of 19 ms.
   That is not evidence of causality. `review.compare()` alone reads without
   a full verification. `review.run()` checks the displayed answer as a whole.
3. `review.take_over()` pauses the work. An untouched script pause has
   `owner: "paused"` and can be released by that channel. In the window,
   change the cutoff to `1797163200136`. The person now owns the pause
   (`owner: "human"`). Even a fresh request cannot release it. Use the
   **Hand back** button to continue, or end the takeover without running.
   A local form error alone, such as a missing required revision before a
   reread, leaves an untouched script pause with the script. An edit to
   correct that error transfers control to the person.
4. Observe again with `observe: true` (no source). If the view changed,
   use the state and new offer in the `stale` response, never repeat the
   previous action. After handback, `review.why()` explains the retained
   recorded span and the new A gap of 1 ms. The rule now reports
   `rejected`. `review.previous()` shows only the previous assessment and
   timeline. A past rule decision, record status or receipt is not retained
   in this history.

`review.continue()` and handback check remaining rows. Read
`review.work.still_supported`, `checked_now`, `pending` and
`no_longer_checkable`. No pending rows does **not** mean a new full receipt.
Likewise `applied` does not mean a rule passed or both records agreed.
If verification fails, a comparison can remain visible with
`full_receipt: false`. If another window blocks the answer, return to the
same view and observe. A superseded or failed visit is not proof of completion.

A validation failure is `failed` only for the reviewed inputs. If the
view changes before final readback, that old error is `superseded`.
Read `review.owner` and `review.busy` separately. During hand-back,
`returning` with `busy: true` can mean a check is running. The additional
`review.draining` flag means a withdrawn read or file selection has not
returned yet. Its result cannot complete the hand-back. After a retake,
`owner: "human"` can coexist with `busy: true`. Wait for the old work to
finish and observe again. Even a fresh ID cannot release a human takeover;
only an untouched `paused` view with `can_release: true` allows that call.

For repeatable window tests, use `--verify-desktop-lese --review <absolute-path-to-docs/examples>`.
This variant supplies fixture selections; use `--verify-desktop-lese --stdio`
for actual system pickers.

#### Saved reads and cancellation

Use `start_only: true` only for `review.compare()` with saved files or
`review.run()` on a displayed comparison. This desktop JSON field is not a
Lese argument. Omit it to wait normally; `false` is invalid. Never include
it with `review.compare_verify()` or `observe`:

```json
{"schema_version":1,"request_id":"<next_request_id>","source":"fn main() = review.compare()","start_only":true}
```

The reply may already be final. On `pending`, observe with the **next** ID
and match `review.progress.visit.request_id` to the **original** request,
`action` to `review-compare` or `review-run`, then read the visit's `status`.
`observed` alone does not confirm completion. Do not replay a missing visit.

For this channel's pending comparison use `review.cancel()` if `can_cancel`;
for its verification use `review.cancel_run()` if `can_cancel_run` in
`review.progress`. Neither can stop a person's read. `applied` acknowledges
cancellation, not worker exit. Observe until both `review.busy` and
`review.draining` are false before starting another read.

#### Saved planner

After a saved comparison, start with the planner collapsed and rows pending.
Send each line as a **separate program** with the latest desktop ID.
Replace `<card-id>` with `review.planner.request_id` from the prepared card,
not the desktop ID. This local example abstains by supplying empty source:

```lese
fn main() = review.planner()
fn main() = review.local_work()
fn main() = review.prepare()
fn main() = review.draft(value: "{\"request_id\":\"<card-id>\",\"source\":\"\"}")
fn main() = review.check()
```

The first two toggle the planner and its work details. Prepare offers
pending rows; use `review.fresh()` instead only when none remain. For a
[single-row proposal](#single-row-proposals), choose a row from
`review.planner.controls` and escape the proposal JSON as above. Check
preflights locally. Neither a preview nor abstention credits a row.

`review.request_set_key()` opens a separate key dialog after consent;
`review.request_generate()` asks to contact the provider, not to run a read.
Only when `can_approve` is true can `review.request_approve()` ask the person
to approve that exact preview for one row, never a full receipt. Readback
omits keys, prompts, drafts and source. `review.cancel_run()` can also
discard an eligible Lese-owned offer or preview. Focusing or editing the
draft by hand withdraws that control, even after undo.
The disposable desktop never receives a credential writer or a live model
provider. Its interactive `--stdio` session has no progress store or live
source choices; use the built-in `--review` probe to exercise those controls
with temporary data. Only this probe can answer its own consent dialogs.

#### Protocol review

**Since Gewyvern 2.10.1.** The `review-protocol` group has
8/8 calls registered. A `planned` reply does not mean the desktop selected
a file, changed the form or ran a diagnosis.

| Purpose | One call per offer, after `fn main() =` |
| --- | --- |
| Choose a review mode | `review.protocol(value: "dns")` |
| Pick a file for a slot or clear its selection | `review.pick_report(value: "report")`, `review.clear_report(value: "report")` |
| Set completed and secondary counts | `review.completed(value: "1")`, `review.secondary(value: "0")` |
| Set timeout and retransmission counts | `review.timeouts(value: "0")`, `review.retransmissions(value: "0")` |
| Request a diagnosis | `review.diagnose()` |

Only `review.diagnose()` takes no arguments. The other seven calls each
take one string named `value`, never `side`.

- **Mode:** `"off"` returns to the comparison form; `"saved"` is for reading
  a saved summary. The protocol names are `dns`, `http`, `http2`, `grpc`,
  `otlp`, `redis`, `postgres`, `mysql`, `memcached`, `mqtt`, `kafka`, `amqp`,
  `nats` and `smtp`. Use the exact lowercase spelling.
- **Slot:** `"report"` is the primary input (UDP for DNS). The other slots
  are `"tcp"` and `"status"`. Neither call accepts a path or `"udp"`.
- **Counts:** `review.completed(value: "")` clears the field;
  `review.completed(value: "0")` records zero. All four counts use the same
  rule: an empty string or decimal digits from `"0"` to
  `"18446744073709551615"`, without signs, spaces or leading zeros.

For the [DNS example](../../docs/leserpent-protocol-review.md), enter
`saved` mode, pick the `report` slot in the host and request a diagnosis.
Inspect `review.protocol.result.origin` and
`review.protocol.result.review.assessment`. Expect `saved` and `gaps`,
even though the step status is `applied`. To separate a count difference
from evidence gaps, read `result.review.evidence` before the numerical comparison.

When `result` is null, check `review.protocol.feedback`:

| Feedback | Next step |
| --- | --- |
| `draining` | The old read is finishing without credit. Wait for `busy: false`, then observe again. |
| `missing_host` | Check the desktop's `leserpentd` helper. Even saved summaries need it. |
| `unavailable` | No compatible Gewyvern reader. A saved summary is still usable. |
| `limited` | The input cannot support that comparison. Omit counts or choose a suitable file. |

After an edit, observe again before retrying.
The timeline's `current` and `full_receipt` do not certify a protocol report.

## Timeline Harness

**Since Gewyvern 2.9.6.** The [Hub and CLI walkthrough](../../LESERPENT.md#verify-a-timeline-readback)
uses a separate, local `leserpent.harness` profile. Build both from the
repository root:

```sh
cargo build --locked --profile lean -p leserpent-cli -p leserpentd
cargo build --locked --profile lean --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target
target/lean/leserpent-lese --harness-catalog
```

The catalog describes a capability, **not** a grant. In the manual
`harness-v1` path the local selection supplies just this named object:

```json
{"action":"observe","target":"timeline"}
```

1. **Review.** The Hub offers a card only for a rendered comparison.
   Its button (or the CLI flag) approves one visit. Neither a planner nor
   an old receipt may select a different window, refresh a connection,
   attach source code or increase the budget.
2. **Dispatch.** The owner sends a single `harness-v1` request over stdin
   with `schema_version: 1`, `card: "timeline"`, a fresh 32-hex-digit
   `visit_id`, the `proposal` and a scalar `value`. That value is the exact
   JSON text of the anonymous `timeline` only, including explicit nulls.
   The [host](src/harness.rs) admits a named proposal against that card.
   The fixed [Lese visit](src/harness/timeline.lese) resolves the one
   control and reads its versioned value. No model service, prompt, credentials,
   labels, raw event timestamps, paths, run IDs or write operations are needed.
3. **Verify.** The VM must return the actual string from the scripted
   observation. A Boolean, guessed constant, wrong target or missing read
   cannot stand in for it. The [CLI](../../crates/leserpent-protocol/src/saved_evidence/harness.rs)
   and [Hub](../leserpent-avalonia/src/Leserpent.Avalonia/TimelineHarness.cs)
   compare the returned visit, card, action, readback and budget to the
   approved request. The Hub also rechecks the [visible rows](../leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Timeline.cs)
   and discards results from replaced or cancelled views. A cancelled
   visit loses its right to update the UI immediately; it cannot yield
   the review slot until its outstanding call returns. A fresh comparison
   clears the previous receipt, even when the values are identical.

The private exchange is bounded to 4 KiB in each direction, a 1 KiB
scalar, two effects (`gui.find`, `gui.observe`), one observation, 10,000
Fuel and a three-second child deadline. No retries. The public
`lese_harness` summary omits the visit ID and duplicate readback. Only a
`verified` summary refers to the adjacent `timeline`; never send an entire
comparison with identifiers to a planner. `unverified` and `unavailable`
do not change the evidence. This does not attest the installed executable,
establish live authority, or implement general registered-object automation.

## Single-row proposals

The [Hub planner](../../LESERPENT.md#propose-one-timeline-read) is a
separate, optional protocol. The [.NET owner](../leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Planner.cs)
owns consent and the current view. The [Rust evaluator](src/harness/planner.rs)
is stateless: each call takes one JSON object on stdin. IDs correlate
messages; they are not proof of permission. Never forward the private
requests or responses wholesale to a model.

| Entry | Local input | Result |
| --- | --- | --- |
| `harness-card-v1` | `schema_version: 1`, fresh 32 lowercase hex `request_id`, anonymous timeline JSON string `value` | Capability card for currently available rows only. No measurements or source. |
| `harness-preflight-v1` | Same fields and the model's raw JSON string in `proposal` | Validate the AST and compile without a value or session. Only `ready` has a source and target. Empty source means `abstained`. |
| `harness-execute-v1` | Same as preflight plus approved `target` and distinct local `visit_id` | Revalidate, register just that row and run the approved source. The private receipt adds request ID, target and source to the usual visit evidence. |

The model receives instructions and the reviewed card, never `value` or
`visit_id`. Return exactly two strings. For example, use the actual card's
ID and only name a row it offers:

```json
{"request_id":"00112233445566778899aabbccddeeff","source":"fn main() = bind(row: gui.find(name: \"timeline.recorded\"), body: gui.observe(target: row, field: \"value\"))"}
```

The only alternative is to bind the observation to a second local and
return that local. No helpers, comments, hidden branches, constants in
place of a read, writes or extra observations. The source is printable
ASCII plus LF, no backslashes, at most 768 bytes. Proposal JSON is at
most 2 KiB. Card input is capped at 4 KiB; preflight and execution at
8 KiB each. The scalar and visit budgets above still apply.

The [desktop verifier](../leserpent-avalonia/src/Leserpent.Avalonia/TimelinePlanner.cs)
checks the visit against the same view and rendered controls. For
`timeline.recorded` it expects `relation:milliseconds`, for `timeline.clock`
the serialized clock bounds, and for `timeline.gap_a` or `timeline.gap_b`
the corresponding gap code. An unknown clock is not a readable estimate.
Only a matching local receipt confirms a read; a model reply never does.

**Continuing a review in the Hub (since 2.9.8).** The evaluator remains
stateless. The desktop checks the entire discovery response before offering
only the pending rows, in discovery order. The offer, preflight target,
preview and approved read must agree on that narrower scope. An empty
remainder cannot start a proposal. A separate **New full card** action
is available then. A model proposal always stops for its own approval.

[Continue checks](../../LESERPENT.md#continue-after-an-edit) instead
authorizes a bounded series of fixed local reads, one per outstanding
row on the selected display. Each uses fresh discovery, preflight,
request and visit IDs, and a checked single-row receipt. No pasted or
generated program enters this path. Failure stops the series. No row
receipt substitutes for `harness-v1`.

[Reopening a review](../../LESERPENT.md#continue-after-reopening) is a
desktop concern. There is no serialized Lese program, suspended evaluator,
restored approval or replay of a previous visit. The first new comparison
determines the work remaining before this host is asked to read a row.

## Hub card rules

Follow the [Hub walkthrough](../../LESERPENT.md#check-a-hub-card-with-lese).
The desktop chooses **one** card and runs one local `hub-check-v1` process
per check. It sends only the source, schema version and the five displayed
measurements. No daemon labels, addresses, credentials, filter terms or
runtime IDs cross this boundary. The rule cannot switch cards or refresh one.

Run `target/lean/leserpent-lese --hub-catalog` for the live registrations
and supported fields. This is the `leserpent.hub` **scalar** profile of
the standalone VM, not the general registered-object adapter. Only
`gui.read` is granted. A target is a per-check integer slot, not a native
object; `gui.observe` reads a single named field and returns text.

| Call | Result |
| --- | --- |
| `gui.list()` | The five semantic control names, independent of UI language |
| `gui.find(name: "topology_phase")` | Resolves one slot for this check |
| `gui.observe(target: slot, field: "value")` | Phase, revision, total or visible row count as text |
| `gui.observe(target: slot, field: "enabled")` | For `refresh` only: `"true"` or `"false"` |

`topology_phase` is `awaiting`, `loading`, `live`, `cached`, `retained` or
`unavailable`. Without a snapshot, `snapshot_revision` and `runtime_count`
are `"unknown"`, not zero. `visible_runtime_count` is the filtered preview
(0 to 6); the full snapshot is bounded at 4,096 runtimes. Decimal strings
preserve all 64 revision bits.

The [example](../../docs/examples/hub-live.lese) has a zero-argument boolean
`main`. A result needs at least one successful observation: listing or finding
alone is `no_reads`. Unknown slots and fields fail. GUI writes are denied
even in an untaken branch. The 16 KiB, 10,000 Fuel, 64 effect and three-second
limits apply per check. `passed` and `rejected` report `effects`, `observations`
and `fuel_remaining`; neither is an independent health check.

## Saved comparison rules

Follow the [GUI and CLI walkthrough](../../LESERPENT.md#check-a-comparison-with-lese).
For source builds the evaluator must sit beside the invoking `leserpent`
or `leserpentd`. To see the actual declarations, run
`target/lean/leserpent-lese --catalog` (JSON, profile `lese.operations`).
The only grant is `evidence.read`. Each program has a zero-argument
`main` returning a boolean. Bind reads before using them in a pure expression.

```lese
fn main() =
  bind(result: evidence.assessment(),
    body: eq(left: result, right: "overlapping_facts"))
```

See [a short-circuit check](../../docs/examples/dns-overlap.lese) for a branch
that compares two counts only when both observations have overlapping facts.
It does not correlate packets or prove delivery.

| Call | Result |
| --- | --- |
| `evidence.assessment()` | String: the original comparison assessment |
| `evidence.status(side: "left")` | String: that side's status, including `missing` |
| `evidence.received`, `evidence.retained`, `evidence.ring_dropped`, `evidence.userspace_dropped`, `evidence.decode_rejected` | Exact unsigned 64-bit cumulative counter |
| `evidence.fact_count`, `evidence.first_ms`, `evidence.last_ms` | Export count and timestamp bounds, not cumulative counters |
| `evidence.before_cutoff` | Boolean, defined only with a cutoff and known last timestamp |

All except `assessment` take exactly one named string, `side: "left"` or
`side: "right"`. Missing measurements are not zeros. Guard reads with
`choose` as needed. A raw status has no fact count or timestamps. An export
with no facts has count zero but no timestamps.

## Result and limits

The [Rust reader](../../crates/leserpent-protocol/src/saved_evidence/lese.rs)
sends only rule source and anonymous scalar measurements over stdin to
`check-v1`. No evidence path, alias, run identifier, scope, packet data,
inherited environment or daemon credentials are supplied. The evaluator
embeds the upstream compiler and VM, authorizes each request, charges the
host read and accepts its receipt. It cannot request a refresh or mutate a
target. Only one immutable comparison is available per process. As with the
daemon, install a trusted binary: this is not OS isolation of arbitrary
native executables.

- Use a regular UTF-8 rule file up to 16 KiB. One invocation has 10,000 Fuel,
  at most 64 reads and a three-second child I/O deadline.
- A completed `lese_check` reports `passed` or `rejected`, `reads` and
  `fuel_remaining`. Exit 0 requires both `overlapping_facts` and a pass;
  a gap or false result exits 3. Neither proves health.
- Exit 2 with a comparison means the rule could not be evaluated:
  `unreadable`, `unavailable`, `compile_error` (one-based line and column
  when available), `not_boolean`, `no_reads`, `read_failed` or `execution_error`.
  Since LeseLang 0.5.2 the diagnostic points to the first invalid escape rather than the
  opening quote. Count Unicode scalar values, not UTF-8 bytes or UTF-16
  units, for columns. The response does not echo the rule.
  A constant is not evidence. Invalid CLI arguments exit 2 without comparing.
- Without a rule, the host is not invoked and there is no `lese_check` field.

## Verify from the repository root

```sh
cargo test --locked --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target --profile lean
cargo build --locked --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target --profile lean
cargo test --locked -p leserpent-cli --profile lean --test saved_evidence -- --include-ignored
```

With `LESERPENT_DAEMON_PATH` set to the corresponding absolute
`leserpentd` path, the desktop executable accepts
`--verify-saved-evidence-window docs/examples/dns-saved-a.json docs/examples/dns-saved-b.json docs/examples/dns-overlap.lese`
to exercise the Hub controls, narrow layout, missing source, rule clearing
and single-row planning with an in-memory HTTP handler. No real provider
or API credentials are used by this probe.
Use `--verify-hub-lese` for the card editor, read-only policy, filtering,
retained snapshots, same-revision replacement and cross-card isolation.
These window checks use synthetic data and do not contact a live daemon.

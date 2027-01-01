# Legacy Leselang VM Compatibility Facade

This crate re-exports native HIR sessions and the optional `leserpent-vm` product
implementation; it does not own another compiler or evaluator. It remains in the
product workspace while its released-API acceptance obligations stay open.

This is the legacy product-workspace package, not the native VM from the
[LeseLang 0.5.2 revision](../../docs/leselang-repository-handoff.md#current-version)
pinned by Gewyvern 2.10.0.
Product code and root tests use `leserpent-vm` directly. New native integrations
use [Team-silvortex/leselang](https://github.com/Team-silvortex/leselang); the
separate product-HIR fixture consumes its real HIR and VM facades with normal
defaults. This local facade remains only for its compatibility acceptance suites;
new product dependencies on it are rejected by the repository gate.

Compatibility CI keeps three distinct configurations: native-only with
`--no-default-features`, product memory execution with
`--no-default-features --features leserpent-profile`, and default SQLite-backed
execution. These are not interchangeable repeated runs. Even shared test bodies
still verify the legacy import path and must not be removed solely because the
independent native consumer or product owner also executes them.

`serde` and `serde_json` belong only to the acceptance fixtures and are development
dependencies. Product/SQLite test support remains optional rather than becoming
unconditional dev dependencies that would contaminate native-only verification.

## Runnable Native Host

Start with [native_counter.rs](examples/native_counter.rs), a standalone Rust
embedding example using only `leselang_vm::native` and the standard library.
It compiles source with a helper, suspends at two typed `counter.add` calls,
accepts host replies and re-enters the original `LocalVm` with one fuel budget.

```sh
cargo +1.98.0 run -p leselang-vm --no-default-features --locked --offline --profile lean --example native_counter
cargo +1.98.0 run -p leselang-vm --no-default-features --locked --offline --profile lean --example native_counter -- --cancel
cargo +1.98.0 test -p leselang-vm --no-default-features --locked --offline --profile lean --example native_counter
```

Normal execution returns 42 after two native calls. `--cancel` stops before the
second dispatch, preserving the first effect (19). `--deny` refuses during
compilation; `--revoke` withdraws authority after the first effect and exits with
failure rather than dispatching the second. Failure output preserves completed
call count, counter state and remaining fuel; failure never implies rollback.
Offline builds require cached locked dependencies.

The adapter owns its catalog, scope-bound identities, current authority, bounded
native mutation and capture-copy accounting. Shared library code owns parsing,
compilation, expression evaluation and reply-gated continuation. No test fixture,
product service, SQLite, runtime thread or second evaluator is embedded here.
This is an atomic scalar example, not complete language coverage, an external
receipt authentication protocol or a production recovery backend. The independent
repository owns the native package and consumer copies. `cargo dev check leselang`
runs the pinned consumer tests and immediate/queued success/cancel modes; the
shared acceptance map checks recorded source hashes and executable targets, not
byte equality with this local compatibility example. The old source exporter is retired.

### Queued Host Driving

Append `-- --queued` to the run command above to drive two local instances from
one compiled IR. The adapter owns a two-event queue and a 64-turn ceiling; each
turn handles one dispatch or one receipt. Polling, native mutation and reply
acceptance are separate operations, so awaiting a delayed receipt does not spend
more fuel or dispatch again. Each instance keeps its own owner, counter and meter.

`--queued-cancel-pending` cancels the first instance before dispatch (zero effects).
`--queued-cancel-reply` cancels after native mutation but before receipt acceptance
(one effect, total 19); the stale receipt is discarded, not treated as rollback.
`--queued-revoke` withdraws authority before acceptance and exits with failure,
also preserving 19. In all three cases the second instance still completes at 42.
The example's live-receipt refusal policy is to fail that instance, not retry it.

Twelve tests now include interleaving, independent fuel exhaustion, foreign and
wrong-typed receipt retries, idle awaiting polls, cancellation and owner drop.
The source is unchanged in the isolated package and independent consumer. This
single-threaded headless loop demonstrates host integration, not a new VM
scheduler, asynchronous language semantics, a real GUI loop or durable recovery.

## Product Benchmark

The reference `language_benchmark` belongs to `leserpent-vm`, not this native
facade. It imports the product HIR and VM directly and needs no SQLite backend:

```sh
cargo +1.98.0 run -p leserpent-vm --no-default-features --release --locked --offline --example language_benchmark
```

`gewyvern_validate leserpent-benchmark` uses that same product target. Its fixed
workload and JSON report are unchanged. The native consumer neither reads nor
requires the product benchmark; the ownership gate checks that it is absent from
the native repository's files and targets. This changes ownership, not language or performance
semantics; historical benchmark evidence keeps its original checkpoint paths.

## Acceptance History

The native two-host pipeline tests also cover result-selected group helpers,
group aliases and early versus captured returns under one fuel budget. Native
catalog compilation supports a field directly over a bound member, including
scalar call operands, without a second evaluator or new IR node. Cold alternatives
remain typed, and early returns do not bypass current authority or cancellation.
The same test source is included in the isolated native source consumer.

Selected data-returning helpers also join atomic, sequential/parallel group and
pure fallback paths before another captured effect: 72 combinations cover all
six bounded data types. Empty/absent and maximum optional/list payloads, overflow
before caller dispatch, cold typing, lazy arguments, revocation and exact fuel
remain part of the same unchanged exported proof. This strengthens acceptance
without changing language APIs or claiming complete independent recovery.

Native saved return stacks can now be structurally admitted through HIR's
`restore_effect_return_stack`, then use the existing pending-reply and stacked
execution path. The two-host checkpoint model serializes three helper return
frames and resumes with the original budget without recompiling or replaying
settled work. Host-authenticated graph/capture provenance, codecs, persistence
and dispatch remain external; this is not a complete durable VM backend.

An already-published flat `all` group can also restore its partial reply barrier
through `PreparedParallelSession::restore`. Accepted members remain accepted and
the same core waits only for missing replies, without preparing/dispatching again
or creating a meter. Native two-payload tests cover every three-member completion
mask and serialized recovery; full mixed-graph and process-crash recovery are
still separate gates, with provenance and settlement owned by the host.

`PreparedSequenceSession::restore` now also derives a flat `seq` frontier from
its accepted prefix, optional awaiting member and unpublished request suffix.
It returns original accepted rows for aggregation and uses the same reply core
for one-at-a-time fresh publication. Numeric/text saved models cover all seven
valid three-member frontiers without repeating preparation or published work;
all twenty invalid arrangements reject before native admission. Original fuel,
host-owned provenance/settlement and complete mixed-continuation gates remain.

The native mixed pipeline now composes those saved collectors with three or more
helper return frames. Across two hosts, 252 frontier combinations traverse an
atomic call, seq/all/repeat, a captured successor and a second group. Discarded
controllers restore without new requests/identities or a fuel reset; exact fuel
matches uninterrupted execution. Stale/revoked/closed hosts and redirected queued
handles reject before tail work, and wrong root receipts retain retryable ownership.
This is a bounded in-memory host-inventory proof, not a portable mixed checkpoint:
the original IR, native captures, reply copies and request inventory stay host-owned.
Production codecs, storage authentication and crash-safe settlement remain open.

Queued native operands can now rebuild through `PreparedCall::restore`, without
retaining an old schema or reevaluating argument expressions. Complete row/name/
position/scalar bounds precede mandatory host admission and original domain checks.
Values move and names rebind to the new schema. Two byte-codec consumer models
drop every original request/schema/IR object, then restore all seven Seq frontiers
using real PreparedCalls with the saved budget and no extra preparation/dispatch.
This removes one native-inventory dependency, not the complete mixed-checkpoint
or process-crash gate; publication, settlement and snapshot authenticity stay native.

Already-assembled flat group values also have a native restore entry:
`restore_group_reply` shares live assembly's cold shape/row checks, then requires
fresh whole-group admission without paying the assembly charge twice. Two
numeric/text byte-codec models restore Seq/All after dropping every original
graph/schema/receipt/meter object, including a zero-fuel boundary. The host must
authenticate committed assembly and saved budget; ordinary completed receipts
still use charged assembly, and lookup rechecks live policy. This is not yet
complete mixed checkpoints or production process-crash recovery.

The saved-group consumer now also composes real captured re-entry from host-owned
bytes: an initial scalar/result/group scope and its group alias suspend under two
return frames, then resume after all original objects are dropped. Both numeric
and text profiles and Seq/All groups retain uninterrupted-result/fuel parity at
every continuation cutoff. The group view rebuilds once per restored execution;
aliases share it, but every return and projection still checks current policy.
Outer cold refusal prevents any capture materialization, and wrong pending
receipts retain input for explicit retry. This is a bounded typed-IR fixture using
existing APIs, not a new wire contract, arbitrary active-group recovery, a
production persistence backend or process-crash acceptance.

The same consumer now combines those captures with an unfinished three-member
Seq and real prepared call operands. Every one of its seven frontiers runs for
numeric/text hosts with a previously completed Seq/All capture. Arguments read
that captured group before suspension; only the unpublished suffix is rebuilt
from saved scalar operands, never reevaluated. Accepted rows and awaiting work
are not dispatched again. Both return frames share the rebuilt captured group,
while fresh group assembly and re-entry retain exact uninterrupted fuel costs.
This fixture adds fixed typed-IR sequential composition, not durable settlement
or extraction completion. The source-compiled extension is bounded separately below.

The parallel extension uses the same operand preparation, captured scope,
assembly and return path with the existing prepared All barrier. All eight
completion masks and six receipt orders run for numeric/text hosts and captured
Seq/All groups: 192 combinations, including every assembly/return fuel cutoff.
After old objects are dropped, recovery restores no calls and dispatches nothing;
wrong identity/index and duplicate receipts preserve input and barrier state.
Explicit cancellation and closed scopes discard partial or ready results without
materializing captured groups or resuming the parent. The host still disposes of
the parent return stack and owns external cancellation. This fixture is fixed
typed-IR composition, not concurrent race acceptance, production persistence
or process-crash settlement.

The source extension parses actual numeric/text programs and uses the existing
`compile_catalog_prepared_group_source` with an explicit type-only host prefix.
Its owned IR enters these same adapters directly, without a second tree or
interpreter. Captured scalar/result/group aliases, prepared Seq/All operands and
two return frames now cover 220 source-compiled frontier/order combinations and
every assembly/return fuel cutoff. Compilation rejects malformed names/types,
stale catalog versions and unauthorized cold calls; fresh restoration still
checks current authority and both return bodies. Seq dispatches only its previously
unpublished suffix; restored All dispatches nothing. This is a bounded source
expression with a host-supplied captured graph, not general recovery, durable
settlement or full extraction. The helper-origin extension below starts empty.

The whole-program fixture uses `compile_catalog_prepared_group_helper_program`
without an external type/value prefix. A source helper executes the first Seq/All;
its authenticated group reply re-enters the original walker and source bindings
create the scalar, atomic member and group aliases before a second Seq/All pauses.
The same checkpoint writers and restoration adapters cover 220 combinations and
every assembly/return fuel cutoff, with no source/helper replay after decoding.
An incorrect first-group owner cannot start the second group. Cold/unused helpers,
live authority, saved graph/identity/budget correspondence and input ownership
remain checked. This is one bounded two-group program family, not arbitrary
program checkpointing, multiple captured graphs, production crash recovery
or complete extraction. No library evaluator, public API or wire format is added.

The bounded-repeat extension uses the same whole-program compiler and checkpoint
adapters for `repeat(times: 3, body: call)` and `seq(head: call, tail: repeat(...))`.
Compile-time expansion retains original ordered names and operation tags; repeated
operations have distinct native receipt identities and result domains. Twenty-four
numeric/text program variants cover 332 additional frontier/order combinations and
every pending assembly/return fuel cutoff. Restoration does not repeat preparation
or completed dispatches. Same-operation wrong-member, foreign-domain and duplicate
receipts preserve input ownership and queue state; a correct receipt still resumes.
Compiler bounds, cold/current authority and committed-byte correspondence remain
checked. This is bounded Sequence IR, not a runtime loop or a general durable VM.
Multiple captured graphs, production persistence, cancellation/crash settlement and
full extraction remain open.

The two-capture extension executes two source helpers before a third Seq/All
pauses. Its host-owned checkpoint table retains both completed graphs, two aliases
per graph, an atomic result and a scalar across two original return frames.
Sixteen numeric/text program variants cover 440 frontier/order combinations and
every pending assembly/return fuel cutoff through the same checkpoint writers and
prepared collectors. Equal graph shapes do not merge native identities; each graph
rebuilds once and cached aliases recheck its own live policy on every access.
Changing either captured domain between return frames still refuses continuation.
The bounded table checks references, owners and descending budgets independently of
exact committed-byte admission. This is a two-capture, three-group fixture, not an
arbitrary graph store, portable codec, production persistence or crash settlement.

`native::Vm::restore_pending` and `native::LocalVm::restore_pending` now attach
host-decoded binding return frames to the original owned session lifecycle.
Whole-forest structural checks precede mandatory native admission; the host must
validate original graph/site/capture identity, current policy, saved fuel and
nonterminal settlement. Success is Awaiting without preparation, dispatch or fuel
charge. Acceptance only makes Ready; explicit polling resumes on the same meter.
The local entry rejects closed scopes and revokes before retained cleanup on
refusal/unwind. Cancellation, owner Drop and sticky terminal states reuse existing
logic. Eight exported regressions cover actual suspensions, successor handoff,
receipt rejection, exact fuel and cleanup/unwind boundaries. Native callbacks/Drop
remain trusted. This is not a codec, crash journal, external collector cancellation
or permission to restore settled work; durable owning-VM integration remains open.

`native::LocalVm::with_metered_host_outcome` now lends the original owned meter to
Awaiting native work, reusing the existing outcome and terminal state machine.
Group result assembly and later capture returns therefore share the saved budget;
charges survive failure/cancellation/unwind without automatic refunds. Native code
must charge correctly and must not replace/refill the mutable meter. The bounded
two-capture byte fixture now combines saved-session restoration, original Seq/All
collectors and explicit reply-gated returns across 440 frontier/order combinations,
all assembly/return fuel cutoffs, 1,760 cancellation/Drop cases and 660 live-policy
refusals. External collectors are explicitly cancelled after revocation, not by
magic on owner Drop. This remains a host-owned bounded codec/model, not a production
durable VM, replay fence, arbitrary checkpoint format or crash settlement.

`native::core::validate_dispatch_lease` now supplies the allocation-free current
attempt/retry/readiness/expiry comparison used by reference journal completion,
retry and successor settlement. Five exported tests cover 1,296 field combinations,
full-width clocks and opaque GUI identity observations. The reference expiry
instant stays inclusive for the current attempt; re-leasing at that instant fences
the old attempt. Both journals now reject completion before retry readiness.
Identity, live authority, terminal-result replay and atomic storage settlement
remain host-owned. This is a pure check, not a durable lease or replay registry.

`native::core::{plan_retry_schedule, validate_retry_schedule}` now separates
semantic retry planning from product error payloads and storage. Positive capped
delays reuse the original backoff and portable clock kernels; exhaustion never
resets the retry count. Both reference journals share exact-next-count, retry
ceiling and future portable-time checks, including the formerly missing in-memory
clock ceiling. Eight exported tests include 20,720 planning and 1,512 commit-check
cases. Native error classification, policy ceilings, deadline handling, current
leases, authoritative terminal replay and atomic settlement remain host-owned.
These numeric proposals neither reserve work nor create timers or retry authority.

Shared dispatch capacity now separates oversized batches from transient pressure
using overflow-safe addition and a common active-slot predicate. Six unchanged
exported consumer tests cover 729 admission and 49 slot combinations, full-width
and zero boundaries, and the original synchronous admission lifecycle. Both
reference journals delegate without moving product policy or transaction ownership
into core; SQLite retains its bounded count. Lowered limits preserve old leases,
while delayed work stays idle until ready. Observations neither reserve capacity
nor provide atomic admission or a new scheduler.

Shared dispatch issuance planning now checks positive bounded lease durations and
portable expiration before host mutation, with exact overflow-safe delivery counts
kept separate from semantic retries. Both reference journals preserve native fault
codes and atomic claim ownership. Successor settlement no longer requires a
fictitious future lease at the maximum clock; regression coverage includes reopen,
replay/cancellation and completion after delivery-budget exhaustion. Six exported
tests cover 294 timing and 17,161 counter cases plus original fencing boundaries.
A numeric plan is not execution authority, a reservation or durable settlement.

## Build Profiles

| Profile | Cargo Features | Entry Points |
| --- | --- | --- |
| Native in-memory | `default-features = false` | `native::{syntax, hir, core, Vm, LocalVm}` |
| Reference in-memory | `default-features = false`, `leserpent-profile` | Released root `Vm`, product operations, ephemeral journal |
| Reference durable | Defaults, or `sqlite-journal` | Released root API and SQLite journal |

The default profile is unchanged. Consumers of the previous database-free root
API must explicitly enable `leserpent-profile`. `sqlite-journal` implies that
profile; there is no silent fallback when a durable journal cannot open.

Product debugger audit acceptance runs directly under `leserpent-vm` (nine
memory cases and fifteen SQLite cases). This facade retains nine memory and
nine durable wrappers over the same audit oracle to check released API paths.
SQLite corruption, peer-cache reconciliation and race tests belong to the
product target, not the native language export. Run direct product acceptance
with `cargo test -p leserpent-vm --test debugger_audit_memory --test debugger_audit_durable`;
use `--no-default-features --test debugger_audit_memory` for the memory-only target.
No runtime, schema or compatibility-default change follows from this ownership split.
Cargo features are additive, not a capability or security boundary.

Scheduling acceptance bodies also live under `leserpent-vm/tests`: run
`cargo test -p leserpent-vm --test backpressure --test clock_boundaries --test retry_backoff`.
The facade's three compatibility targets include those exact bodies through
the released HIR/VM aliases, preserving all 34 test names and assertions without
maintaining duplicate implementations. Every suite covers both memory and SQLite,
so both owners require `sqlite-journal`; none belongs to the native source export.

Product dispatch acceptance runs with
`cargo test -p leserpent-vm --test dispatch_scheduling --test dispatch_authority_memory`.
Only the scheduling target requires SQLite. Run the two memory authority cases
with `--no-default-features --test dispatch_authority_memory`. The facade retains
its 12-case scheduling wrapper and all 23 memory-profile cases, including the
direct product/facade type-identity check. Both routes use the product-owned
authority oracles; native export requires neither those helpers nor the product crate.

Admission, shared-worker concurrency and allocator recovery also use canonical
product bodies. Run
`cargo test -p leserpent-vm --test admission --test concurrency --test restore_allocator`
for the 51 product cases, or select `leselang-vm` for the identical released-API
inventory. Both require SQLite. The distinct product/facade reopen comparison
in `tests/recovery.rs` remains a legacy compatibility check, not a self-comparison.

Group preparation, prepared result capture and receipt integrity acceptance use
`cargo test -p leserpent-vm --test prepared_groups --test prepared_bindings --test group_receipts`.
The facade runs the same 23 cases through shared canonical bodies. These targets
require SQLite and stay outside the native export; their transaction, restart,
concurrent-successor and forged-receipt checks do not establish native durability.

Group binding, captured dataflow and conditional exit acceptance run with
`cargo test -p leserpent-vm --test group_binding --test group_capture --test group_dataflow --test group_conditional`.
Use `leselang-vm` for the same 68 released-API cases. Both owners require SQLite;
the shared bodies preserve whole-graph recovery, original receipt/frame checks,
shared fuel, transactional successor creation and whole-unit compaction. Pure
language mechanisms and the cross-product/facade restart proof stay separate.

Result-driven chains and sequential/parallel group tails use
`cargo test -p leserpent-vm --test result_binding --test successor --test dataflow --test group_tail --test parallel_group_tail`.
Select `leselang-vm` for the same 81 released-API cases. Both routes require
SQLite and preserve inherited authority, atomic successor creation, legacy
journal migration, frame correspondence and protected whole-chain retention.
Their canonical bodies and compatibility wrappers are excluded from native export.

Product control-flow acceptance runs with
`cargo test -p leserpent-vm --test control_flow --test iteration --test conditional_exit --test computed_groups --test selected_groups`.
Use `leselang-vm` for the same 47 released-API cases. Both routes require SQLite;
generic language/core tests remain separate. Lazy selection, shared fuel,
transactional group preparation and exit/successor commit fences retain their
original coverage, without adding these product targets to native export.

Both reference profiles reject fresh debugger audit attribution after completion
(`LSV4033`), including ordinary and propagated sibling cancellations. Only an
exact original command replay returns the original audit timestamp; refusal does
not overwrite terminal results or existing audits. Shared memory/durable tests
cover identity conflicts, principal-scoped keys, deadline/success refusal and
SQLite reopen. Product debugger identity/policy stays outside the native core;
the in-memory profile still loses its state when destroyed.

Audit retention follows the owning effect/group in both reference profiles.
Compaction removes only audits whose effects were pruned, releasing their command
and principal-scoped idempotency reservations. Retained effects and unfinished
groups keep exact replay; no-op/invalid compaction keeps audits unchanged. Memory
cleanup scans audits once per deleting batch rather than once per removed effect.
Pruned continuation identities remain unknown, not reusable execution grants.
Hosts own retention and any longer-lived audit/deduplication archive.

Audited cancellation consults the same authoritative completed-state path as
ordinary cancellation before local cache decisions. Long-lived shared-journal
observers can replay later committed audits and forget externally pruned results,
without adopting unknown pending work or weakening pending-image checks. Audit
identity/clock preflight and final transactional first-commit arbitration remain
unchanged; two-thread identical/competing command tests check one attribution and
one original timestamp, not multi-host or process-crash recovery.

Reconciliation distinguishes missing, pending and completed journal records in
one lookup when no terminal result is cached. If a peer completes and prunes work
before this VM observes the result, the next terminal command discards its stale
local pending entry rather than leaving a fake task. Live pending work is neither
adopted nor discarded; malformed records and read failures preserve the cache.
This is lazy per-token reconciliation, not an automatic global cache refresh.
Already cached terminal replay keeps its lightweight existence check.
Image-only memory restores have no outbox row and remain locally authoritative:
an untracked memory continuation is not evidence of durable retention.

## Product Protocol Ownership

The released `DispatchLease`, `RetrySchedule` and `FailedEffect` paths are exact
specializations of runtime-core's host-defined request/error containers. Both
reference journals use those types directly, without data conversion or copies.
Wire fields, defaults and nested request admission are unchanged. Product error
classification, retry policy and the `RetryDisposition` enum (including variant
imports) stay in this adapter; no generic delivery data grants replay authority.

`leselang-command` owns the Leserpent `EffectOperation`, `EffectResult`,
`PresentationEnvelope`, `PresentationOperation`, `PresentationResult`,
`DebuggerCancelResult`, `Value` and `StructuredField` payloads. The reference VM re-exports those exact types
at their released root paths; no wrapper, conversion, wire tag or schema change
is involved. `leserpent-protocol` consumes the adapter directly and no longer
links the VM or SQLite merely to describe a pending GUI operation.

`PresentationOperation::from_effect` also maps all 62 GUI effects in the adapter,
including their fixed wait timeouts. The VM constructs one common authority
envelope around that payload after charging the original single fuel unit, then
runs its unchanged request validation. Non-GUI effects retain the command/query
lowering path, confirmation and identity rules. The mapper is only a data copy,
not a validation certificate, and does not expand groups or run computations.
Frozen request bytes and refusal precedence are checked both before and after
this migration by `src/presentation_request_tests.rs` without requiring SQLite.

`PresentationOperation::matches_effect` owns the borrowed request payload checks
for those same 62 effects. The VM selects GUI operations through the existing
host signature catalog, then checks capability/envelope identity before matching
the payload. Image, successor grants, canonical token and effect ID still precede
that stage; budget equality still follows it. A non-GUI/GUI category mismatch
retains `LSV2013` rather than running the wrong envelope's authority checks.
Wire decoding may reject malformed principals before admission begins; native
requests retain their original VM fault order. This matcher does not validate
canonical source, restore ownership, authenticate a caller or authorize dispatch.

The adapter's `query_matches_effect` and `command_matches_effect` now own the
four query and four command payload rules. Fixed log pagination, exact filters,
deployment targets, command/idempotency IDs, revision, Leselang origin, non-dry-run
execution and operation-specific confirmation retain their released semantics.
The VM supplies its canonical continuation sequence and saved revision; the
adapter derives expected IDs, never copying them from a received command.
It checks authority first and budgets afterward; cross-category refusals and
native/wire/restore fault order are frozen by `src/control_plane_request_tests.rs`.
These borrowed predicates do not authenticate envelopes, validate canonical input
or provide replay protection. Non-language registration commands still fail closed.

`EffectOperation::validate_request(OperationRequestContext)` now composes those
product rules outside the VM: operation category, declared capability, envelope
schema/principal grammar, then payload correspondence. `authority()` borrows the
original principal/capability pair without copying or authenticating it. The VM
keeps complete image/token admission, identity allocation, original budget grants,
validated request decoding and its `LSV2011`/`LSV2012`/`LSV2013` mapping. No request
or continuation wire format changes. A frozen 70-operation reference comparison
and VM-free adapter matrix preserve cross-category and conflicting-error order.
This removes product policy from execution, not the remaining complete native
pipeline or host-neutral durable recovery gates.

`validate_preflighted_effect_request(EffectRequestView, canonical_sequence)` now
shares the full post-image correspondence path: cold successor capabilities,
canonical identity, derived product IDs, operation checks, then budget equality.
The caller's trusted identity hook borrows the original token once, only after
cold authority passes; opaque local tokens need no Clone/Debug/serde/Send bounds.
The VM still admits the whole image first and retains checked current/legacy
deserialization and released fault mappings. Frozen 70-operation comparisons and
1,680 cold-body/conflicting-error cases preserve refusal order. A VM-free parsed
two-call capture chain shares this gate before wire-restored reentry, with the same
result, prepared effects and fuel. Equality is not provenance, current authority
or a recovery grant; no wire, journal or native completeness claim changes.

The construction half now uses `leselang_command::lower_effect_operation` too.
It owns GUI/query/command envelopes, Leselang origin, non-dry-run and confirmation
metadata. The VM still generates identities from its own sequence, through a
once-only factory which GUI requests never invoke. Fuel debit and image creation
remain before lowering; complete request validation remains afterward. The image
now moves into the request instead of being cloned again. Seventy-operation wire
checks and 1,120 frozen construction comparisons preserve successful bytes and
fuel/identity/type/authority/deadline fault order. Construction is not admission
or dispatch; neither confirmation metadata nor declared grants prove live authority.

`leselang_command::continuation_schema` owns the released schema tags 1-11,
result-binding version selection and version/group compatibility. The root VM
constants remain exact re-exports. Borrowed preflighted entries require bounded
binding structure and an explicit sequence ceiling; they do not allocate identities
or authenticate groups. VM frame validation still checks structure first, maps
group/version refusals to the original faults, then validates token, program
counter, result type, semantic captures and budgets. A frozen pre-migration
matrix compares 22,848 frames, including conflicting failures and legacy group-only
versions. This is product protocol extraction, not host-neutral durable recovery.

`GroupResultBinding` is now the exact `leselang_command` type at its released VM
path. The adapter owns its closed saved fields, optional defaults, ordered sequence
observations and bounded-IR group classification/schema choice. It also owns the
predecessor/successor version predicate. None of these checks authenticate owners,
reserve sequence numbers or authorize recovery. The VM's private
`ReferenceGroupResultBinding` extension composes plan admission and retains request/
capture validation, fuel ownership, execution and journal integration without
converting or copying the frame.
Frozen tests compare 288 frame/classification cases and legacy bytes; adapter tests
cover 4,900 version/owner edges, including deliberately unauthenticated owner text.

`MergePlan`, all 14 `ExecutionOrder` variants and the released branch-count/name
constants are exact adapter re-exports too. The original `MergePlan::new` remains
an unbound parallel constructor with the same 64-member/name limits, `Fault` type,
`LSV2401` message, complete input conversion and owned string buffers. Its shared
`validate_shape(MergePlanShapeLimits)` checks binding presence, successor names,
count and unique ASCII names without walking saved bodies. The VM supplies its
original ceilings, maps shape refusals to the original faults, then retains deep
group admission and journal/request checks. Shape success and unchecked serde are
not recovery grants. Frozen tests cover 1,120 plans plus constructor/wire defaults;
VM-free adapter tests and exact type/variant imports preserve the public boundary.

Group-plan correspondence is adapter-owned through `validate_preflighted_plan`
and explicit `GroupPlanLimits`: flow/order, prefix names/signatures, ordered
reservations, caller fuel ceilings and bounded collision-free successor naming.
Shared admission keeps structure preflight before the rule, then native encoding,
full binding typing and scalar-result requirements. The VM supplies unchanged limits
and maps refusals to the same `LSV1409`; request identity/authority, authentic
receipts and durable recovery still cannot be bypassed. Frozen before/after tests
compare 3,360 cases across ten valid forms and 14 orders, plus search exhaustion
and conflicting error precedence. The VM-free source/capture/reentry fixture also
composes the new rule with explicit admission, preserving both successor calls,
result, preparations and fuel after wire restoration; five corruptions refuse
without execution or resource changes. This is correspondence, not full admission
or a complete host-neutral recovery protocol.

`validate_group_binding` composes that entire ordered admission path in the adapter,
shared by the VM and the source-to-captured-reentry fixture. `GroupBindingLimits`
holds explicit plan/capture policies; the caller's once-only encoding hook still
owns capped serialization. Typed binding/plan/native failures preserve the VM's
original faults and precedence. Native payloads move without Debug/Clone/Send/Sync
requirements, and generic diagnostics redact them. Early refusal skips encoding;
unwind propagates without retry or rollback. Outer plan shape, original binding
association, request authority, receipts and journal recovery remain separate gates.

`validate_preflighted_group_requests` now owns the complete admitted plan/request
correspondence pass. Borrowed native row views preserve ordered prefix signatures,
group owners, inherited authority/revision/deadlines, exact prefix fuel, reserved
successor spelling, capture types and strictly decreasing successor fuel. The VM
still runs full plan admission first and retains every request/frame, receipt and
journal gate. Shared inherited-context comparison uses the existing core kernel;
it deliberately does not admit budgets or decide fuel progression. Captured member
type lookup also shares the same bounded-body walker rather than duplicating it.
Forty real memory-journal snapshots across ten Seq/All flow forms produce 2,880
frozen corruption comparisons. The VM-free parsed group/reentry proof now checks
original and restored request rows before both captured successors, with unchanged
results and fuel. Opaque local row tokens need no Clone/Debug/serde/Send support.
This is product correspondence, not current authorization or independent recovery.

Atomic and group successor pairs now also share the command adapter's
`validate_preflighted_successor_pair`. The VM still admits parent then child
requests, requires a non-scalar completed result and applies its original result
domain/size gate before delegation. Shared schema/body, context, descending fuel,
increasing identity, next-before-prior final typing and capture-retention checks
preserve the existing LSV1407/LSV1405 mapping. Nine actual pairs from seven
tail/capture/dataflow/conditional/Seq/All flows retain 576 frozen comparisons.
The VM-free source fixture uses the same pair gate after bounded wire restoration
with unchanged results, preparation and every fuel cutoff. Borrowed opaque local
tokens need no native traits; hooks retain ordered calls, refusal and unwind.
Identity allocation, live authority, receipts and durable settlement stay native.

`EffectResult::matches_control_plane_effect` owns the eight control-plane reply
correspondence rules in the adapter. Queries keep runtime/history/log identity
checks and legacy image-only matching; mutations require the original saved
command ID, applied status where applicable, and the debugger timestamp bound.
The composed adapter entry checks the VM-supplied saved result type before this
borrowed matcher, then retains the original query revision and output-limit
checks before moving the reply into a value. The matcher alone does not authenticate the saved envelope, enforce revisions
or budgets, validate domain records, or grant replay authority. Before/after
cross-type, refusal-order, dispatch and SQLite-restart tests preserve the original
`LSV2101`/`LSV2102`/`LSV2103` results and first-terminal replay.

`EffectResult::into_control_plane_value` now owns all eight control-plane
reply-to-value conversions. It takes the original declared result type, not
authority inferred from a received generic command result. Wrong categories and
types return None; successful conversion alone certifies neither correspondence
nor validity. The shared atomic reply entry's query revision/item gate runs before conversion,
retaining the log ceiling and inspect's legacy non-list policy. Vectors, strings
and command boxes move unchanged; inspect keeps its original boxing only after
the checks pass. The 77-type refusal/wire matrix and before/after buffer-identity,
query-policy, dispatch and journal tests preserve the released representation.

`EffectResult::into_effect_value` now composes GUI/control-plane correspondence,
declared types, query revision/item limits and owned conversion outside the VM.
`EffectValueContext` borrows original execution data; it has no implicit defaults
and is not an authority certificate. The VM supplies its saved effect, type,
operation, revision and limit, mapping `EffectValueError` back to unchanged
`LSV2101`/`LSV2102`/`LSV2103` faults. Legacy image-only query/GUI matching, mutation
command IDs, inspect's non-list behavior and the fixed log ceiling are unchanged.
The reply is consumed on success or refusal; no buffer clones, codec, meter,
dispatch or retries are added. Full value/byte/identity/authority/lease/journal
gates remain host-owned. Frozen before/after comparisons and a VM-free 70-operation
matrix retain native/wire results, fault precedence and original buffer owners.

`ResultValueDomain` now composes received-value admission in the adapter using
the core `HostResultDomain` contract: saved type, shared value bounds, output
ceiling, then an explicit native encoding hook. The zero output ceiling rejects
even empty queries here, unlike the earlier atomic conversion gate. The VM keeps
its original limits/name grammar, capped JSON encoder and exact fault mapping;
its `PendingReply` ownership and prior identity/authority gates are unchanged.
Move-only native failures are preserved without Debug/Clone requirements. Frozen
before/after tests, all 77 value types and VM-free retry/cancel/unwind tests prove
the boundary without certifying receipt authenticity or independent recovery.

`Value::project_scalar` now owns the product field-to-scalar mapping in the
adapter. It copies only the requested exported scalar, without serializing or
cloning whole replies; unsupported fields return None. It does not validate or
meter inputs. The VM still maps refusal to `LSV1405` and charges the original
execution budget; product capture rules are delegated to the adapter below.
The 77-type/12-field matrix and before/after frozen capture tests preserve
optional-text states, enum tokens and legacy frame behavior. This is a reference
adapter boundary, not a generic durable-frame implementation.

`ProjectedResult` and `ProjectedField` now belong to `leselang-command` with exact
VM re-exports. Capture construction, versions 1-5, ordered scalar validation,
kind/optional-text rules and stored-field correspondence move together, with no
wire conversion or payload copies at the boundary. The shared core still owns
the opaque-key scalar field and validator. Adapter failures are payload-free;
the VM retains `LSV1405`, canonical lexical/group checks, authority, budgets and
journal recovery. All 70 operations across five vocabularies keep their bytes,
including unversioned v1. Valid projections are not raw-result type admission,
trusted version provenance or a complete host-neutral recovery implementation.

The three result/group binding specializations are also exact adapter re-exports.
`ProjectedGroupExt` now owns group capture, saved member validation, ordered
signature matching and projected-result correspondence over the unchanged core
containers. The VM explicitly supplies its 1-63 member interval and original
branch-name predicate, then maps adapter refusals to `LSV1405`. Saved validation
still precedes signature/receipt comparison. The adapter has no implicit VM cap,
authority check or journal ownership; it does not admit raw result types or
original branch arguments. Before/after VM boundaries, mixed-version groups for
all 70 operations and exact alias/buffer proofs preserve this contract.

`validate_captured_projection_accesses` now owns the product's restored-scope
assembly and closed-field access policy in the command adapter. It delegates to
the shared bounded HIR walker: saved fields never widen to the current catalog,
conditional results intersect field sets, and group aliases keep exact member
names and operations. The VM supplies node/depth ceilings; the composed adapter
entry validates structure first and canonical type/group checks afterward.
The observer alone
does not validate schemas or authenticate frames; member fallback still requires
the canonical checker. Cold branches, namespace collisions and all 70 operations
across five versions retain their original behavior, bytes and `LSV1405` mapping.

`ResultBinding` is now another exact command-adapter alias of the shared core
container. `validate_result_binding` composes structure, closed-field access and
canonical type reconstruction in the original order. Callers supply capture,
group and access limits plus the group-name predicate; scalar-only captures keep
their literal-wrapping path. `validate_result_binding_structure` remains available
for earlier structural gates. The VM retains policy defaults, schema selection,
fault mapping, authentic frame admission, budgets and journal recovery. Successful
type validation alone does not authorize restore or prove the original program.

`validate_result_binding_extension` and `validate_group_capture_correspondence`
now own product capture-retention and original-row comparison policy in the
command adapter, over the unchanged generic core walkers. Callers supply limits
and group-name policy. The VM retains raw/frame admission, schema/identity/fuel
ordering and journal transactions. `CaptureReplayError` distinguishes a mismatch
from failed projection validation, preserving contextual `LSV1407`/`LSV1409`
versus `LSV1405`. Full row scans still report late malformed values after a match;
aliases never replace required original names. Frames remain borrowed, while
selected scalar projection copies and group-validation scratch remain unchanged.
These comparisons alone do not validate whole frames, raw identity or authority.

The adapter's borrowed `ResultView` now unifies raw/saved scalar projection,
exact name/operation member selection and owned capture construction. The VM
uses that same type without wrapping data, retaining only policy defaults,
metering and `ResultViewError` mapping (`LSV1402` access versus `LSV1405`
projection). Member selection borrows the original row; field reads copy the
selected scalar, while capture explicitly copies the saved projection. Saved
captures are neither upgraded nor implicitly revalidated during reads/copies;
raw group capture alone uses the supplied member limits/name predicate. Complete
admission remains mandatory before execution, especially for duplicate names,
raw reply identity and malformed saved schemas. Debug output contains no payload.
The 70-operation/five-version adapter lifecycle joins read, capture, wire restore,
complete binding validation and replay comparison without linking the VM.
Frozen before/after reference tests preserve fault order and pointer identity;
the existing re-entry/snapshot matrix retains every original fuel boundary.
This is product adapter isolation, not generic durable recovery or full extraction.

`leselang-command/tests/captured_execution.rs` now joins those data APIs to the
production HIR evaluator without linking the VM or SQLite, including test-only
dependencies. Parsed flat `seq`/`all` results pass through group/member aliases,
two computed atomic successors and a scalar tail. Every saved binding can make a
wire round-trip before re-entry with identical results, captures and total fuel.
The proof restores all five closed vocabularies, tests every smaller fuel grant,
and rejects malformed/cold-field frames, wrong replies and revoked fixture policy
before restoration. Scalar recovery/conditional successors do not swallow native
projection or fuel failures. The fixture supplies bounded headless replies and
native accounting; HIR owns expression execution and scope restoration. This is
not a second evaluator, real GUI dispatch, authentic receipts, graph-journal
recovery or a complete reference/native-VM parity claim. CI runs it separately.

Product request preparation now also lives in the command adapter:
`prepare_preflighted_effect_in_scope` borrows admitted raw effects, resolves
computed arguments and assembles computed `seq`/`all` members on the same HIR
executor, scope and fuel. The VM supplies its original limits and maps typed
`EffectPreparationError` variants to unchanged fault/recovery channels. No new
interpreter, fresh meter, dispatch or authorization is introduced. This low-level
hook assumes whole-expression admission; it does not validate opaque raw payloads
or enclosing group counts/names. Native hooks must not dispatch. Preparation is
declaration-ordered even for `all`; failure does not refund previous work.
Frozen before/after tests preserve requests, borrow/own behavior, fuel, scope and
fault order. The adapter-only proof now also runs computed group parameters
through wire re-entry and all fuel cutoffs, with cold refusal and late failure
checks. Authenticated dispatch and durable graph recovery remain separate gates.

The product snapshot/re-entry bridge is also shared with the command adapter.
`snapshot_preflighted_result_scope` and
`resume_preflighted_result_binding_in_scope` supply product views to the existing
core/HIR kernels; `ResultCaptureHost` supplies explicit scalar/result/group
accounting, projection-error mapping and saved-projection refusal policy. The VM
retains its original costs and group restrictions, without owning another set of
row-conversion closures. Scalars charge before copying, snapshots project before
charging, and restored saved projections remain exact borrows. Shared insertion
order and scope cleanup are unchanged, including native refusal and unwind.
Both the full adapter-only execution proof and focused policy tests use this
production bridge. It assumes prior complete admission, adds no default meter or
authority, and is not a journal codec, dispatch driver or durable recovery API.

`PreflightedResultEnvironment` now connects those shared product mechanisms for
both the VM and its VM-free proof: field/member access, recursive preparation and
snapshot construction no longer need duplicated environment implementations.
`ResultExecutionHost` extends capture policy with explicit cold/selected request
checks, prepared-data observation, selected-field policy and typed failure maps.
The host is borrowed, may be unsized, and stays the same through computed groups.
`ResultExecutionLimits` is explicit; the outer HIR evaluator uses its effect limits
and the original meter. Construction does not admit input or grant dispatch.
The VM preserves its prior admission gates, costs, faults and saved-row policy.
Focused tests cover native ownership, cold/late refusal, every fuel cutoff and
unwind cleanup; no public VM, wire, schema or durable-recovery contract changes.

Continuation result-type validation now reuses the HIR host signature catalog,
instead of maintaining a second 70-operation type table in the VM. Frame/schema,
token syntax and program counter still precede signature lookup; binding and
resource checks follow it. Structured/compute frames retain `LSV2015`, wrong
result tags retain `LSV2016`, and canonical source/sequence checks remain separate.
`src/continuation_contract_tests.rs` freezes all 70 signatures, wire and memory
restoration, cross-type refusals and SQLite corruption/reopening before and after
the change. A refused restore does not replace pending work or advance IDs, and
journal loading does not repair a corrupted result tag. This removes duplicated
reference policy, not product types or the remaining host-neutral recovery gate.

`PresentationResult::matches_effect` checks all 62 reply payloads in the adapter
using borrowed data, including original operation correspondence, fixed wait
timeouts, optional-text distinctions, child-count bounds and focus navigation.
The shared reply entry calls it before `Value::from(reply)` moves the owned reply
into its original result shape, then checks `Value::result_type()` against the
saved result type. Strings are moved rather than copied. Legacy image-only resume still permits a
missing operation, while saved-request resume checks the original envelope.
This predicate does not authenticate an envelope or admit a continuation.
Type checks, `LSV2103` mismatch faults, terminal replay and authority gates remain
in the reference VM; characterization tests passed before and after migration.

The product value enum and its ordered, recursive fields retain their exact
Serde declarations and shared scalar type. Their legacy unknown-field decoding
policy is unchanged; this is not the strict daemon wire-v1 envelope format.
Type tags and reply conversion are data operations, not payload validation.
`Value::bounded_leaf_items` now checks the released product leaf rules in the
adapter without copying strings or traversing structures. Empty queries count
as zero and empty scalar lists as one; list/history ceilings are caller-supplied
while logs retain their fixed product limit. This is not full domain-record
validation, correspondence or admission. `validate_value_items` now composes those
leaves with adapter-owned structured traversal using an explicit borrowed stack.
Callers supply depth/field/query ceilings and the name predicate; duplicate names
remain local to each structure, with each child checked before the next sibling.
The VM retains original limits, `LSV2403` messages, per-execution budgets and
encoded-size gates (`LSV2102` ordering unchanged). Saved navigation and max-length
values retain their legacy rules. The native value model is unchanged.

The traversal copies no payloads and uses no recursive Rust calls. Its saturating
item count is not an exact-overflow certificate or an aggregate-work/byte limit;
those remain caller gates. Frozen VM comparisons preserve all starting-depth and
field/child refusal boundaries. The VM-free capture proof uses the same validator;
the 77-type matrix, explicit policy, deep-value and hook-unwind tests cover the
adapter directly. No receipt authority, schema, journal or product version changes.

The adapter's closed matrix covers all 62 presentation operations and replies,
including strict field decoding, optional text and focus-navigation asymmetry.
Reference re-entry still consumes those original types. These are protocol data,
not grants or authenticated receipts: validation, revision fences, dispatch,
continuation ownership and journal recovery remain unchanged in the VM/host.
The reference VM still depends on product types; this removes a reverse product
dependency, not the remaining complete-core extraction or GUI parity gates.

## Native Boundary

`native::Vm` is exactly HIR's `StackedControlSession`, not a parallel evaluator.
It borrows original IR and retains one fuel meter across synchronous reply-gated
slices. Hosts provide catalogs, live policy, authenticated identities, native
dispatch, bounded captures and cancellation delivery. No timer, thread pool,
global lock, database, GUI toolkit or product DTO is required in the native
normal/build dependency closure.

`native::LocalVm` is the optional `LocalStackedControlSession` from shared HIR.
It takes a `LocalExecutionScope` whose weak lease the host has installed in its
native authority, requests and result domains. The original session still owns
the sole meter and all evaluation/reply state. Completion/failure close the scope
before returning; cancellation and Drop close before retained-session cleanup.
An escaping native unwind closes the scope even when the caller catches it and
keeps the wrapper. Ordinary pending reply rejection preserves both input and
liveness. This wrapper is intentionally !Send/!Sync; `native::Vm` is unchanged.
It does not preempt callback-local cleanup or cancel external native collectors.
Reply validation uses shared `PendingReply::try_accept_in_scope`: an escaping
identity/policy/view/type/value panic revokes before the core drops its pending
identity, frames or input, while ordinary rejection leaves the scope open.
The same scoped entry also stops after synchronous revocation inside a normal
callback. A normal Cancelled rejection seals the enclosing session instead of
rearming a dead handle. Callback/cleanup unwind still follows the conservative
HostUncertain path; unscoped acceptance does not infer this local lifetime policy.
For externally owned scopes, HIR's legacy/prepared Seq and All collectors also
offer `try_accept_in_scope`: normal revocation seals Cancelled, drops unpublished
suffix/results and preserves the original rejected input. Ordinary refusals stay
retryable. This does not expose LocalVm's private owner or automatically cancel
an enclosing session, external dispatch, handed-off results or other executions.
Their explicit `poll_in_scope` also gates request publication and All result
handoff, stops after callback revocation and fences retained prefix/suffix cleanup.
Original fuel is never refunded; ordinary preparation refusal remains terminal.
Start/correlation and already handed-off requests still require host liveness checks.
Polling also fences retained re-entry owners, rejected restored prefixes and
failed successor correlation through the same execution path. Successful language
recovery keeps the lease open and exactly preserves the unscoped VM's fuel.
Already-consumed callback inputs and deeper evaluator temporaries remain outside
these cleanup boundaries; this is not native callback preemption or rollback.

Wrap adapter work between poll and acceptance with `LocalVm::with_host_work`.
Only Awaiting enters the callback; other states return the original input.
Normal output, including a native refusal, remains verbatim and does not accept
or resume the session. Escaping callback unwind seals the original core
HostUncertain and revokes before retained pending-state cleanup. The host still
authenticates the input, bounds work and owns external cancellation/rollback;
this boundary does not make dispatch exactly once or sandbox native callbacks.
For normal native returns that must end the execution, use `with_host_outcome`
and `native::HostWorkOutcome::{Pending, Cancelled, Failed, Uncertain}`. Only Pending
retains the session; the other variants close before pending cleanup and preserve
Cancelled, Failed or HostUncertain even if cleanup panics. Outputs remain original
host-owned data. Return collectors/queues inside Cancelled(output), then explicitly
cancel/dispose them after the lease is revoked; prior effects are not rolled back.
The outer Ok means the callback ran, not that the operation succeeded. Neither
panic nor error-code inference is needed; no wire format or automatic retry is added.

`tests/native_embedding.rs` proves two scalar-host source/helper/capture/reply
verticals and negative policy, receipt, cancellation and fuel cases.
`tests/native_host_pipeline.rs` runs a continuous atomic-program matrix for a
stateful integer counter and a structured text/visibility GUI-acknowledgement
model. Both use the same parser/compiler and native LocalVm, with loops, folds,
helper returns, captured predecessors and two effects. The matrix also exercises
every fuel budget below completion, stale/invalid receipts, live policy changes,
four cancellation boundaries and shared-IR execution isolation. It runs unchanged
in the exported standalone consumer. No new runtime API or evaluator is added.
The mixed matrix connects atomic calls, a seq/all/repeat group, a captured atomic
successor and a second seq/all group through the original prepared collectors
and group assembly. The two hosts cover twelve program combinations, reverse
parallel replies, group provenance/order/count rejection, parent cancellation,
policy revocation, shared-IR isolation and every smaller fuel budget. This is
bounded flat-group composition, not a new scheduler or durable exactly-once fence.
These proofs are not complete reference-language/group coverage, a real GUI adapter, durable recovery
or the planned full `host_embedding.rs` proof. The independent repository owns
syntax/runtime-core/HIR and the native facade, not the complete durable VM or
the product/reference profile. Its all-features builds stay native.
See the [embedding contract](../../docs/leselang-embedding.md#native-vm-build-profile)
and [extraction gates](../../docs/leselang-embedding.md#repository-extraction-readiness).

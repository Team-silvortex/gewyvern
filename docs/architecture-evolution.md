# Architecture Evolution

This page describes how the released `2.10.x` architecture should deepen
without dissolving its boundaries. It is directional guidance, not a promise
that a feature belongs to a particular version.

Start with the [canonical blueprint](architecture-blueprint.md), then use the
[coordination protocol](architecture-coordination.md) for individual changes.
Historical version narratives live under [history](history/index.md).

## From Product Stack To Debugging Fabric

The pre-2.0 work assembled three strong ideas:

- Gewyvern turns bounded kernel evidence into protocol-aware explanations.
- Leserpent turns many runtime instances into durable, recoverable authority.
- Leselang makes GUI and code control share one typed semantic boundary.

The post-2.0 task is not to add a fourth unrelated product. It is to make these
ideas compound into a replayable, protocolized network debugging fabric.

The compounding loop is:

```text
incident
  -> bounded evidence
  -> deterministic explanation
  -> typed remediation or experiment
  -> durable effect receipt
  -> new evidence
  -> replay and comparison
```

Improvements to the Gewyvern/Leserpent assembly should shorten, strengthen, or
clarify this loop. This is not a restriction on independent language consumers:
Leselang's [embedding architecture](leselang-embedding.md) owns its host-neutral
direction and future OS shell profile without expanding Leserpent's scope.

## Evolution Horizons

### Horizon 1: Protect The Released Loop

Current `2.10.x` work should:

- preserve machine and wire compatibility
- keep Linux evidence collection reliable and bounded
- keep GUI, CLI, and Leselang origin parity green
- improve startup, deployment, recovery, diagnostics, and packaging
- retain exact security, resource, and performance evidence
- keep all existing core capabilities usable without an account

This horizon changes implementation freely when necessary, but does not add a
new authority or capability family.

### Horizon 2: Remove Boundary Debt

The next architectural leverage comes from cleaner extraction, not more
surface area.

Priority seams:

1. Keep `silvortex-bounded-io` and `silvortex-identity` free of product
   semantics and preserve their single-source safety and compatibility tests.
2. Preserve the completed identity extraction: old domain paths, scalar wire
   bytes, rejection rules, and shared Rust type identity must remain stable.
3. Keep Gewyvern installer integration separate from diagnosis semantics and
   feature-gate it when independent package publication requires that split.
4. Ratchet ASP.NET mutation paths toward Rust daemon authority until the Web
   line is only a renderer and compatibility adapter.
5. Split large Leselang VM/UI and Leserpent runtime/persistence files along
   their existing public contracts.
6. Generate strict foreign-language codecs and renderer bindings from stable
   schemas where generation removes hand-maintained semantic duplication.

Extraction succeeds only when behavior and protocol remain unchanged.

### Horizon 3: Deepen The Advantage Zone

After boundaries are cleaner, deepen capabilities that reinforce the loop:

- richer protocol program models grounded in real evidence
- better causal comparison across replayed sessions
- safer experiment and remediation plans with explicit rollback
- stronger multi-authority topology views without merged authority
- more complete renderer adapters generated from the Leselang UI schema
- community-authored protocol packages with reproducible attach/replay proof

Breadth is useful when it improves the same debugging model. Breadth that needs
a new truth owner belongs outside the core.

### Horizon 4: Optional Adjacent Systems

Independent tracks may mature without becoming prerequisites:

- Etragon with reproducible model artifacts and evaluation
- Windows native clients
- production signing and notarization
- hosted collaboration or subscription services
- additional physical-device and kernel matrices

Each track must consume the open protocols and preserve local self-hosted
authority.

## Delivery Through Another Product

**Design direction, December 29.** A person asking "did the two windows
overlap?" need not know the names of the collector, language or reader.
The application answering that question must be able to say which windows
it compared, what was missing and which assumption changes the answer.
Make those details available for inspection without making their vocabulary
a prerequisite for using the result.

For example, the [saved comparison](../LESERPENT.md#verify-a-timeline-readback)
can start with two exports. Replace just the second one with a stopped
collector's status. Even if every counter reconciles, status supplies no
event times. If that run also lost observations, report the loss. The first
export remains readable. A verified read of this gap is not a positive
answer to the original question.

The [desktop reselection check](development.md#leserpent-session-comparison)
tests the difference between an answer and permission to present it.
A valid answer to the original comparison arrives late, after someone
cleared B or selected the very same file again. Neither change lets that
answer confirm the current view. The person can request another review
without choosing A or the rule again. This is an observed local control
transition, not evidence of a resumed background task.

Keep three claims separate:

- **Produced:** the collector accounts for the run and reports what it
  retained, what it dropped and whether publication failed.
- **Consumed:** the named reader recognizes those distinctions on the
  actual input. A successful helper process or a valid receipt alone does
  not establish an overlap. A file label cannot establish live identity.
- **Useful:** someone can tell what is known, change the relevant choice
  and recover the reasoning from the same evidence. A source-build test
  of the reader does not establish installed usability or first-use clarity.

**Observed boundary, December 30.** The [installed replay](project-status-system.md#december-30-calibration)
now connects the first two claims for saved UDP statuses. A failed run and
a clean restart shared the same file path, but the receiver had to replace
the old result, preserve the unchanged side and still decline to infer a
time span. The same distinction survived the absence of an optional local
reviewer. Those observations say nothing about whether a first-time user
would know what to do next or whether two live sessions share an identity.

**Window handoff, 2.9.8.** Preserve the person's choices, not the
authority of a previous answer. In the [Hub](../LESERPENT.md#verify-a-timeline-readback)
an edit retires the outstanding comparison and any proposal or readback.
Only a completed observation can become the one previous summary.
Its display text is not a saved session, a runnable task or an input.
The operator can ask for both inputs to be read again and the new timeline
to be verified in one action. Even the unchanged side is read afresh.
An unavailable side stays a gap. A cancelled read cannot publish a result
or an error, and the next read must wait until its predecessor exits.
In a [private upgrade and rollback](../project/status/evidence/leserpent_hub_handoff_20261230.json)
the version string never changed. The actual launch path and the window's
own response distinguished the two builds. Both checks matter: the first
establishes which build was selected, the second what a caller received.

**Continue the question, not the approval (2.9.8).** The window
keeps one [dependency record](../apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineChecks.cs)
alongside the summary. It remembers which rows were checked and compares
their basis against the next successful read. Each side has a private
selection identity and a digest of the projected source, including any
binding. Only the derived cutoff flag is excluded. This is equality of
observations, not proof of equal file bytes or source authority.

| Row | When a previous check still applies |
| --- | --- |
| Recorded interval | Both selections, observations and the interval agree. The cutoff does not change recorded event times. |
| Gap on one side | That selection, observation and gap agree. A cutoff gap also needs the same threshold. Missing observations cannot carry a check. |
| Clock estimate | Never across reads. A new read measures a different sampling interval. |

The [current work list](../LESERPENT.md#continue-after-an-edit) contains
only labels for sides and rows. An unavailable interval can still have
a visible label, but it is no longer a checkable value. A completed
check of the whole display covers its checkable rows; the reverse is
not true. The owner recomputes
the assessment, alignment and selected rule on every comparison. It
does not infer authority, a rule verdict, a new receipt or causality
from a matching row. An edit revokes any unfinished work immediately.
Confirmed rows may still apply after a reread. The old request must
finish before a new reviewer takes the slot.

**Taking control during a review (2.9.9).**
[Take over](../LESERPENT.md#take-over-a-review) separates three questions:
who can decide what happens next, which earlier checks are still supported,
and whether a reader is still busy. The person can edit immediately.
The old reader loses permission to update the screen or checkpoint, but
it keeps its slot until it exits. Returning to identical inputs cannot
revive a proposal, a preview or a delayed reply.

A manual comparison is inspection, not consent to continue. Handing back
authorizes one fresh comparison and fixed local reads of its outstanding
rows. A failed receipt stops the review with the person in control. A
second takeover preserves the confirmed prefix. Neither handing back nor
ending manual control sends a model request, and neither can undo a
request already sent. This ownership decision belongs to the open window,
not to a saved progress file or the Lese language.

**Explaining a return, 2.9.9.** [Why these checks?](../LESERPENT.md#continue-after-an-edit)
describes the decision at reread. A later receipt changes the remaining
work, not the reason the item appeared. The Hub derives both from the
same assessment. Reasons stay out of checkpoints, the local checklist
contract and provider cards. A missing item alone cannot prove recovery.

**Closing the app, 2.9.8.** [Opt-in progress](../LESERPENT.md#continue-after-reopening)
preserves the question across sessions without resuming an old program.
The [record](../apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineReview.cs)
stores file selectors or scoped instance fingerprints, a cutoff, a rule
path if selected, and dependencies of checked rows. A replacement of B
before closing invalidates B's contribution even if the same file is picked.
Restore resolves both live selectors against the current Hub before
changing either. It does not fetch evidence, restore the old display or
credit any work. An explicit comparison or continuation must reread both
sides. Only then can the same row rules above retain a check.

The [local store](../apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineReviewStore.cs)
has one versioned, authenticated encrypted slot under
`leserpent/timeline-review-v1` in the OS profile. The key is a separate
owner-only file on Unix, **not** protection from a process with that user's
access. Do not export the directory. A writer compares the last seen
revision under a file lock, flushes a private staging file, then replaces
the slot. A competing edit cannot silently overwrite a newer save or
resurrect a deletion. A forced quit can lose uncommitted edits. This is
not a power-loss guarantee or a cross-device interchange format.

**Still a candidate.** Passing review authority to another host or
acting without a fresh decision is outside this feature. The
[read-only Harness](../apps/leserpent-lese/README.md#timeline-harness)
does not provide unattended continuation, durable delegation or write access.

## Pace By Contract Layer

### Fast Moving

- protocol packages and examples
- renderer-local UX and accessibility
- diagnostics and operator guidance
- test fixtures and community evidence
- internal module extraction

### Deliberate

- GewyLang and Leselang syntax
- runtime IR and UI IR
- command/query domain additions
- adapter capability and receipt shapes
- deployment topology behavior

### Slow Moving

- evidence truth ownership
- authority and revision semantics
- durable continuation format
- replay determinism
- open-source core boundary
- wire compatibility and secret policy

The slower a layer moves, the stronger its migration and retained evidence must
be.

## Independence Targets

The monorepo is a coordination convenience, not an excuse for one inseparable
binary.

- Gewyvern remains a standalone debugger and reusable runtime/compiler core.
- GewyLang remains a reusable authoring and lowering toolchain.
- `leserpentd` remains a standalone authority service.
- Leserpent CLI remains a standalone operator surface.
- Leselang targets a fully independent embeddable control language, with
  Leserpent as a reference host rather than a required dependency.
  Runtime extraction, optional GUI profiles, and a distant nuis OS / sirius
  kernel shell follow the embedding contract, not the product release gates.
- Avalonia, mobile, and Web remain replaceable renderers.
- Etragon remains an optional standalone advisory service.

Independent publication may come later. Existing dependency-closure tests
enforce the extracted language frontends; the Leselang VM, UI, and observe
crates still need product-type extraction before full independence is proved.

## Monolith Reduction

Large source files are not automatically bad, but they become dangerous when
they hide more than one authority or contract boundary.

When touching a large module:

1. identify the existing public contract
2. separate parsing, validation, state transition, persistence, and rendering
   internally
3. keep one authority entry point
4. add characterization tests before moving code
5. preserve serialized forms and error codes
6. measure compile time and runtime before and after

Do not split files merely to lower line counts. Split where tests can prove a
stable semantic seam.

## Proof-Driven Maturity

Architecture maturity is demonstrated by:

- malformed input fails closed without process loss
- cancellation and shutdown remain bounded under hostile peers
- crash recovery preserves one durable authority
- replay produces stable conclusions
- GUI, CLI, and Leselang produce equivalent command plans
- renderers reject schema and capability drift
- independent processes expose exact resource and performance baselines
- compatibility bridges can be removed from a test topology without changing
  core semantics

The [status tensor](project-status-system.md) records current evidence,
independence, blockers, and next gates. A high score is a snapshot, not a reason
to stop falsifying the architecture.

## Decision Filter

Prefer a proposed change when it answers yes to most of these:

- Does it improve a real debugging loop?
- Does it strengthen observed evidence or make uncertainty clearer?
- Does it preserve exactly one truth owner?
- Can GUI, CLI, and Leselang share the result?
- Can the result be exported, replayed, or compared?
- Does it keep privileged behavior bounded?
- Does it preserve standalone and self-hosted operation?
- Can tests prove the behavior without relying on one machine or UI?

Defer it when its main value is genericity, feature count, or imitation of an
established tool category.

## Current Thesis

The strongest path after 2.0 is:

```text
protect contracts
  -> remove reverse dependencies
  -> shrink compatibility authority
  -> deepen evidence/action replay
  -> broaden adapters and community proof
```

That path creates a category advantage. It does not ask Gewyvern to beat every
packet analyzer, proxy, observability platform, or GUI framework at its own
game. It makes the whole evidence-to-action loop something those isolated tools
do not provide.

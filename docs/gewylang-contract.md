# GewyLang Language And IR Contract v1

This document is the normative stage and version contract for GewyLang.
Grammar details remain in [the canonical EBNF](gewylang.ebnf), while this page
defines the boundaries between syntax, compiler representations, and runtime
projections.

The machine-readable contract stamp and source bounds are owned by the
zero-product-dependency
[`gewylang-contract`](../crates/gewylang-contract) crate and described by
[`gewylang-language-contract-v1.schema.json`](contracts/gewylang-language-contract-v1.schema.json).
`gewyvern::dsl` re-exports the same Rust items for source compatibility, but
external generators and inspection tools can consume the contract without
linking the Gewyvern runtime.

The product-independent [`gewylang-syntax`](../crates/gewylang-syntax) crate
consumes that contract and owns bounded source loading, package/include graph
expansion, the canonical syntax AST and parser, and frontend summaries. Its only
normal dependency is `gewylang-contract`, so editors, generators, and static
inspection tools can parse GewyLang without linking Gewyvern. The
product-independent [`gewylang-compiler`](../crates/gewylang-compiler) crate
then owns function expansion, parameter substitution, canonical rule lowering,
and direct string/file compiler facades. For observation templates,
`SemanticHost` is the only place where product-specific values enter lowering; its `BindingMaterializer`
trait is the only completion boundary from canonical assignments into a host
binding. The `gewyvern::dsl` facade preserves the established API and error
shape while one explicit host implements both protocols and produces
`TemplateBinding`.
The product-independent [`gewylang-ir`](../crates/gewylang-ir) crate owns the
stable Binding IR and Analysis IR report values, diagnostics projections, model
comparison, history snapshots, deterministic stage fingerprints, and the
`CompilerProjectionHost` protocol. Its product-independent workspace dependency
closure contains only `gewylang-contract`; serialization and SHA-256 libraries
are external implementation details. It coordinates all three stable report
projections and preserves host diagnostic failures. Gewyvern remains the
concrete adapter that maps runtime bindings and registry diagnostics into those
values.

## Portable Event Runtime

`gewylang-contract` uses `core` and `alloc`. For an embedded host, depend on
`gewylang-ir` with `default-features = false` as well. Its only dependency in
this configuration is `gewylang-contract`. It retains observation roles,
ordered sequences, transactions, branch machines, field guards, partitioned
cursors, windows and timing. The default `std` feature adds the system-time
adapter, compiler projections, diagnostics, wire codecs and fingerprints.
Keep the compiler and tooling out of the embedded build graph: Cargo can
unify features requested by another consumer of the same package.

The host supplies observations, scalar field lookups, timestamps and the
window horizon. No matcher reads a clock. `new` keeps the default timestamp
type (`SystemTime` with `std`, `core::time::Duration` without it). For the
same source in both configurations, use `with_event_time` explicitly:

```rust
use core::time::Duration;
use gewylang_ir::TimingCollector;

let mut timer = TimingCollector::with_event_time(
    10, Some(Duration::from_millis(20)), &["start", "end"]
).unwrap();
timer.complete(&[Duration::from_millis(2), Duration::from_millis(12)]);
assert_eq!(timer.finish().late, 0);
```

An embedded host can implement [`EventTime`](../crates/gewylang-ir/src/clock.rs)
for its own counter. Use one ordered time domain throughout a window;
normalize counter wrap and reset outside the matcher. See the
[host parity tests](../crates/gewylang-ir/tests/host_time.rs) for sequence,
transaction and partition timing. The host must supply an allocator: bounded
counts do not mean allocation-free execution. This build does not implement
a kernel loader, scheduler, hot swap or state migration.

Check the standalone feature graph separately from a workspace build:

```sh
cargo test --locked -p gewylang-ir --no-default-features
cargo build --locked -p gewylang-ir --no-default-features --lib --target aarch64-unknown-none
```

The second command requires the corresponding Rust target. It builds a
bare-metal library, not a bootable image or a test of a particular kernel.

## Offline Event Transitions

For **already decoded events**, a host can call
[`compile_transitions`](../crates/gewylang-compiler/src/transitions.rs) with
an in-memory source, the expected template name, a fresh table and a typed
row binder. This separate profile uses the same Syntax v1 frontend. It is
not an observation step, a new wire stage, a `gewyc` binding or an eBPF
program. No changes to Binding IR v1, Analysis IR v1 or their fingerprints.

The [profile grammar](gewylang.ebnf#offline-transition-profile) supplies
ordered selectors. The host binds names once to distinct byte-sized event
IDs, typed guards and a closed action record. The
[portable table](../crates/gewylang-ir/src/transitions.rs) has three views:

| Query | Eligible rows |
| --- | --- |
| `command` | One explicit boundary before a reply is available. |
| `raw` | Only unguarded reply rows; a numeric observation is required. No transaction is invented. |
| `step` | First row matching the event, optional inclusive range and **all** guards against the previous state. A missing value is not zero. A missing state satisfies neither `state` nor `unless`. |

The table allocates when binding, not when matching. It rejects duplicate
boundaries and selectors covered by a single earlier row. The caller owns
state and applies the selected action; no match has no effect. A failed
bind returns a source diagnostic, not a partial table. The
[portable tests](../crates/gewylang-ir/tests/transitions.rs) use a vocabulary
unrelated to the product.

### Generated Rust Bindings

Use `gewylang_compiler::compile_transition_bindings(source, template)` for a
closed vocabulary. It returns Rust source or a diagnostic, never writes files
and has no product dependency. Add the compiler under `[build-dependencies]`
and Serde with derive support under `[dependencies]`. A small input,
[`lamp.gewy`](../crates/gewylang-compiler/tests/fixtures/lamp.gewy):

```gewy
template :lamp
|> events :SWITCH, :tick
|> states :mode.default, :off, :on
|> facts :enabled
|> effect :show, :color, :red, :green
|> counters :count.extra, :totals, :switches, :duration.total
    |> members :size.bytes, :groups.host, :ticks
|> counters :tally, :sessions, :finished
|> on :SWITCH, :state.off, :enabled, next: :on, show: :green, count: :switches
|> on :tick, :unless.off, extra: :ticks, tally: :finished
```

Use a fixed source chosen by the host, not user-supplied Rust or a report.
For a standalone build script:

```rust
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=lamp.gewy");
    let source = fs::read_to_string("lamp.gewy")?;
    let code = gewylang_compiler::compile_transition_bindings(&source, "lamp")
        .map_err(|error| format!("lamp.gewy: {error}"))?;
    fs::write(PathBuf::from(env::var("OUT_DIR")?).join("lamp.rs"), code)?;
    Ok(())
}
```

Inside a Rust module define, for example,
`type Groups = std::collections::BTreeMap<String, usize>;` and then
`include!(concat!(env!("OUT_DIR"), "/lamp.rs"));`. The generated
`bound_rules()` returns ordered tuples of the event, optional inclusive
range, guard names and a typed decision. The host evaluates selectors
**before** projecting the matching decision. It need not link the compiler.

A switch in the off state with the enabled fact sets `Decision.next` to `Some(Mode::On)`,
selects green and makes `decision.count.increment(&mut totals)` increment
only `switches`. No row implies no update, **not** a reset to the first state.

| Declaration | Generated contract |
| --- | --- |
| `events` | Required. `Stage` uses byte-sized IDs in declaration order. Match the exact event spelling, never persist those IDs. |
| `states :type` | Required. `next` is optional. `.default` makes the first variant the type default, not the default transition. `.tag` accepts identifier input only. |
| `facts` | Optional `Fact` vocabulary. Omit it if no local facts are used. A final `:name.host` delegates remaining matches to an existing typed decoder. |
| `effect :key, :type` | Optional by default. `.default` selects the first variant on omission. `.host` uses an existing enum with a default and unit variants. The host must use the same snake_case to Rust variant mapping. |
| `counters :key, :bank` | The first key names the increment type. Up to four dot-separated keys share the same bank; no cross-bank writes. Bare members are writable unit increments. `.total` (usize), `.bytes` (u64) and `.host` (a type named for the field) are read-only to rules. |
| `binding` | Closed `Decision.bind` vocabulary for owner slots. Default `keep`, required `replace`, optional `taint` and `release`. |
| `index`, `by` | [Generated indexes](#generated-indexes) with optional rows selecting a typed composite key. No map access in a guard. |
| `members` | Extend the preceding local vocabulary, not an index. Not a rule or a new declaration. |

Use ASCII snake_case names of at most 64 bytes, each component beginning
with a letter. Events may also be all uppercase. Only counter members may
use a digits-only component after the first word, for example
`http_200_rpc_errors`. The wire field keeps its spelling. Names that would
collapse to the same Rust variant (e.g. `status_200` and `status200`) are
rejected, even across `members` lines. Host aliases cannot shadow generated
types. No arbitrary Rust expressions, type paths or file names are accepted. The [compiler tests](../crates/gewylang-compiler/tests/transition_bindings.rs)
exercise this example, rejected names, output types and bounds.

### Compiled Guard Dispatch

Use `compile_transition_program` instead of `compile_transition_bindings` when
the host can name its summary and finish events at build time. The row API
above remains available for custom qualifiers and dynamic tables. For the
compiled path, add `gewylang-ir` (default features optional) alongside Serde.
For example, extend the lamp's events with `:stop, :report`, change
`:color` to `:color.default`, and use this in the build script:

```rust
use gewylang_compiler::{TransitionProfile, compile_transition_program};

let code = compile_transition_program(&source, "lamp", TransitionProfile {
    summary: "report",
    finish: "stop",
    cause: Some("show"),
    max_value: u16::MAX.into(),
}).map_err(|error| format!("lamp.gewy: {error}"))?;
```

The generated module has `bound_select` instead of `bound_rules`. Example
inside that module, with the lamp initially off:

```rust
let mut mode = Mode::Off;
let mut totals = Totals::default();
let action = bound_select(Stage::Switch, BoundInput::Observation(None), |guard| {
    guard.matches(None, Some(mode), Color::Red, false, |fact| fact == Fact::Enabled)
}).unwrap();
assert!(totals.apply(action).project(&mut mode));
assert_eq!((mode, action.show, totals.switches), (Mode::On, Color::Green, 1));
```

- `BoundInput::Command` is separate from `Observation(None)` and
  `Observation(Some(0))`. A raw numeric lookup rejects every guard
  (`|_| false`); it must not invent an orphaned transaction.
- The first matching row wins. Numeric tests precede lazy guards in source
  order. Pass the **same** number and the pre-transition state to
  `matches`. Unknown qualifiers, duplicate commands, out-of-bounds selectors
  and rows covered by earlier ranges with equal or weaker guards fail the
  build. Even `0..=u64::MAX` needs a number.
- Only the finish event can use `cause.X`. The profile names a defaulted
  **effect key**, not a Rust type. Set `cause: None` to disable cause
  guards and use `()`. Rust resolves variants of a final `.host` fact.
- `bank.apply(action)` increments all selected aliases of **that bank** in
  declaration order and returns the action. `action.project(&mut state)`
  returns whether `next` was specified, even for a self-loop. Neither
  operation performs the other. No match returns `None`.

See [standalone tests](../crates/gewylang-compiler/tests/transition_program.rs)
for role checks, range coverage, host facts and source diagnostics.

### Saved Evidence Host

The following are conventions of the [offline binder](../src/evidence/machine.rs),
not additional grammar or protocol names in the IR. The
[ordered cursor](../src/evidence/framed/ordered.rs) returns the positions
before an observed anchor, never advancing on a stale or out-of-range one.
[SMTP](smtp-evidence.md#maintaining-the-submission-rules) can mark skipped
turns missing; [Redis](redis-evidence.md#maintaining-the-serial-rules)
rejects any skip; [Memcached](memcached-evidence.md#maintaining-the-binary-rules)
bounds earlier silence only after a unique key match.
[MQTT](mqtt-evidence.md#maintaining-the-delivery-rules) instead follows
directional packet IDs across an explicit session timeline.
[Core NATS](nats-evidence.md#maintaining-the-routing-rules) distinguishes a
linked publication from the first observed receipt on the requester.

| Binding | Contract |
| --- | --- |
| `events!` | Bind validated wire fields to generated event IDs. Internal events cannot appear in a saved frame. An optional field may be omitted; a required nullable field must be present. |
| `policy!` | Bind typed Rust observations to the compiled selector. A `summary` row reads an already known state, optionally refined by a number. Only a single `state.X` guard or no guard is allowed, never `next`. |
| `scope`, `bind` | Typed decisions, not arbitrary key expressions. Select a bounded lookup before reading state; decide what happens to that binding separately from the reported outcome. |
| `count`, `extra`, `tally` | Use the keys declared for each bank. For example, `count.extra` and `tally.extra` each allow two increments from one decision in that bank. Unknown names and wrong destinations fail binding. |

Each native host's [build script](../src/evidence/host_build.rs) selects exactly
one policy from the [reader catalog](../src/evidence/catalog.rs). It watches that
source and writes [compiled dispatch](#compiled-guard-dispatch) to the package's
own `OUT_DIR` only after validation and only if the generated bytes changed.
A broken sibling policy blocks a full product build, not a targeted host test.
The [preflight](development.md#saved-evidence-iteration) uses the same
[adapter](../src/evidence/policy_build.rs) without writing Rust.
Rebuild after editing rules. Reports cannot supply source. The [Rust host](../src/evidence/machine/bindings.rs)
validates incoming fields and calls the selector directly. There is no
first-use table allocation, guard-name lookup or fallible policy load.
The [reference tests](../src/evidence/machine/tests.rs) bind the original
source independently, compare decisions and guard order around selector
boundaries, and check each generated counter bank. The host chooses
**when** to apply each projection. A captured frame cannot increment an
exchange tally. A retransmission can contribute multiple frame observations
but only one terminal transaction. Raw keys, ordering, weighted sums and
links to original event positions stay with the host.

#### Binding A Host Observation

Inside `machine::policy!`, declare a route as **(event, number, prior state)**.
For example, the [MQTT host](../src/evidence/mqtt/policy.rs) separates
session evidence from packet evidence:

```rust
fn session(&self, present: bool, previous: Option<usize>)
    => (Stage::Session, Some(present.into()), None) {
    Fact::Previous => previous.is_some(),
    Fact::Duplicate | Fact::Same => false,
}
```

This is a Rust macro fragment, not report input or new Gewylang syntax.
The number and state are evaluated once. Fact expressions run only when a
rule reaches that guard, in source order. Keep them pure: later rows may
ask again. The optional last two inputs are the cause and gap flag, as in
[SMTP](../src/evidence/smtp/policy.rs). A route with `or Control` tries
that stage only on **no match**, never after a matching no-op. The
[dispatch tests](../src/evidence/mqtt/policy/tests.rs) check both cases.

#### Generated Indexes

Both Rust emitters support indexes. The row visitor validates the same
declarations but does not generate storage. Without an `index` there is
no index code. With one, create a fresh `BoundIndexes::default()` for each
independent timeline, session or connection. Storage uses `alloc`, not
global state. Keep the same append-only report vectors for its lifetime.

For example, [Memcached](../src/evidence/memcached/binary.gewy) uses the
same projection for normal lookups and delayed boundaries (excerpt):

```gewy
|> effect :scope, :scope, :operation_tag, :tag
|> binding :keep, :replace, :taint, :release
|> index :open.slot, :tag.u32, :operation.host
    |> by :scope.operation_tag, :tag, :operation
    |> by :scope.tag, :tag, :none
|> on :identity, scope: :operation_tag
|> on :request, :orphan, next: :pending, bind: :replace
|> on :request, next: :ambiguous, bind: :taint
```

Call `indexes.slot_open(scope, tag, operation)` with the validated inputs in
declaration order. This selects `(tag, Some(operation))` or `(tag, None)`.
The scope is **not** another key component. In
[MQTT](../src/evidence/mqtt/delivery.gewy) the sender of a publication
and the peer of its acknowledgement must address the same slot.

| Index mode | Generated operations for an index named `x` |
| --- | --- |
| `slot` | `slot_x(...)` opens one entry without inserting. Read `index()`, then consume the entry with `begin` or, when release is declared, `resolve`. |
| `resettable` | As above. `drain_x()` immediately detaches all live owners and returns their indexes, not already released records. |
| `unique` | One input. `bind_x(&key, rows, row)` appends a record. `lookup_x(&key)` returns `None` for unseen, `Some(Some(i))` for unique and `Some(None)` for reused until the timeline ends. |
| `claim` | `claim_x(...)` is true only for the first occurrence of that tuple. Distinct indexes never share claims. |

- Declare `binding` before a slot. Put `keep` first. Other local effects
  are not binding operations, even if they use the same variant names.
- Inputs: 1..4 distinct names with `u8`, `u16`, `u32`, `u64`, `usize`, `bool`,
  `.host` (same name in PascalCase) or `.host.side` (shared `Side` alias).
  Host keys need a total order; unique aliases also need `Clone`.
- Without `by`, all inputs form the key. Only slots accept projections.
  Cover every variant of one preceding local effect exactly once, using
  1..4 columns of the same width and types. `:none` makes a column optional;
  it is not a wildcard. No empty rows or columns, unused inputs or repeated
  input in one row. These checks run [before any rule](../crates/gewylang-compiler/tests/transition_program.rs).
- Rebuild after changing declarations. The report supplies no program,
  key expressions or capacity overrides. Input validation, cardinality
  limits, epoch and opcode checks stay with the host.

#### Transaction Lifecycle

Keep the visible record and its live lookup separate. The [host helpers](../src/evidence/machine/lifecycle.rs)
and generated indexes append to the existing report vector.
The returned index stays valid after
completion, reset or key reuse. It is not a wire ID or a position in the input.

1. Validate the event, then ask the policy for the lookup scope **before**
   reading transaction state. A missing key does not create a record. Use a
   single optional index for a serial envelope, not a synthetic map key.
2. Read the prior state, then let the rule decide whether to start, link,
   advance or close. On `replace`, `slot.begin(decision, rows, make)`
   appends and binds a new row. Declaring `taint` adds a fourth argument:
   a callback on the prior owner before binding a new row. It runs only
   on `taint` and requires a live record. Rejected starts do not call `make`.
3. Use `slot.resolve(index, decision)` to check ownership for `keep` or
   `release`. A stale index or a creation operation returns false without
   changing the key. A delayed boundary must verify ownership **before** recording a
   witness. Retaining a key cannot overwrite an existing completion.
   Discarding a session drops its keys even if `finish` leaves the state unchanged.
4. Run [`settle!`](../src/evidence/machine/lifecycle.rs) once per disjoint range
   of settled records. It asks `summary` for the final state and optional number,
   projects host metadata and applies the exchange tally, not the frame count.
   Pending records participate. End of input is not evidence of success.

[SMTP](../src/evidence/smtp/summary.rs) settles each connection's new suffix,
keeping absolute indexes. [MQTT](../src/evidence/mqtt/exchange.rs) and
[NATS](../src/evidence/nats/exchange.rs) wait for the full timeline. A NATS
inbox stays ambiguous after reuse, even if its first request timed out.
Redis timing samples require exact ordered coverage; do not open a transaction
from a reply shape.

## Contract Identity

Every public compiler-stage payload carries this shape:

```json
{
  "language": "gewylang",
  "syntax_version": 1,
  "stage": "analysis_ir",
  "stage_version": 1
}
```

The fields have independent jobs:

- `language` prevents a generic consumer from confusing GewyLang with another
  language or IR family.
- `syntax_version` identifies the accepted canonical source-language contract.
- `stage` identifies the semantic compiler boundary represented by the payload.
- `stage_version` identifies the contract for that specific boundary.

Consumers must match all four fields before interpreting stage-specific data.

## Canonical Stages

| Stage | Version | Meaning | Primary surface |
| --- | --- | --- | --- |
| Source syntax | `1` | Canonical `.gewy` grammar and source semantics. | [`gewylang.ebnf`](gewylang.ebnf) |
| `expanded_ast` | `1` | Expanded package composition, declarations, provenance, and `use` graph. | `gewylang-syntax` |
| `binding_ir` | `1` | Stable materialized-binding projection represented by `gewylang_ir::BindingReport`; execution uses Gewyvern's `TemplateBinding` adapter. | `gewylang-ir` / `gewyc binding` |
| `analysis_ir` | `1` | Diagnostics-enriched program and reason model projection represented by `gewylang_ir::IrReport`. | `gewylang-ir` / Gewyvern analysis adapter / `gewyc ir` |

The stage names are protocol identifiers. Human-facing prose may use
"Expanded AST", "Binding IR", and "Analysis IR", but serialized output must
use the exact lowercase identifiers in the table.

## Pipeline

```text
GewyLang Syntax v1
  -> gewylang-syntax
  -> Expanded AST v1
  -> gewylang-compiler + explicit SemanticHost
  -> canonical assignments
  -> gewylang-compiler + explicit BindingMaterializer
  -> Gewyvern binding adapter
  -> Binding IR v1
  -> validation and supportability analysis
  -> gewylang-ir + explicit CompilerProjectionHost
  -> Analysis IR v1
  -> runtime planning and export projections
```

The private parser structs, canonical assignment units, and Gewyvern host
implementations are implementation details. The public host traits may evolve
compatibly without a stage-version bump when the observable syntax and stage
contracts remain unchanged. Public `gewylang-ir` values are stage-contract
types and must follow the corresponding stage version.

## Source Syntax v1

Syntax v1 is the source contract defined by:

- [canonical EBNF](gewylang.ebnf)
- [syntax guide](dsl-syntax.md)
- [canonical style](gewylang-style.md)
- [vocabulary reference](dsl-reference.md)

Source files do not require a version pragma. The compiler assigns the current
syntax contract during parsing and reports it on later stage surfaces.

Accepted migration-only spellings are not part of Syntax v1. They may be read
for compatibility, but generators and maintained repository sources must emit
the canonical grammar.

## Source Graph Safety Contract

Binding compilation and Expanded AST inspection use the same source-graph
loader. The loader applies these limits before lowering:

- each source is a regular file containing at most `262144` bytes
- `gewy.pkg` is a regular file containing at most `65536` bytes, with no
  duplicate identity, entry, source-alias, or dependency-alias fields
- one compilation consumes at most `256` source files, including the entry
- filesystem includes nest at most `32` levels below the entry
- the entry and every included source consume at most `4194304` bytes together

Reads are bounded by actual content rather than trusting an earlier metadata
length. Manifest symbolic links are rejected, and Unix source opens use
no-follow semantics on the resolved file to close the final-component
metadata/open race. Entry-only `include "..."` compatibility files and canonical pipeline
`include(...)` steps share the same cycle detection, path confinement, and
budgets. Local paths resolve from the containing source while remaining inside
the package root; dependency paths remain inside their declared dependency
root. Entry, alias, and included module sources also share the same
layout-preserving comment normalization; comment-free sources stay borrowed.

These are fail-closed resource and path rules for Syntax v1, not new syntax or
new IR fields. Changing the private loader without changing these observable
limits does not require an IR stage-version bump.

Semantic expansion has an independent budget: one compilation may consume at
most `16384` expanded calls, function use may nest at most `64` levels, and one
value after placeholder substitution may contain at most `262144` bytes. These
limits apply to acyclic graphs too, preventing repeated function use or local
bindings from producing exponential CPU or memory growth.

## Expanded AST v1

Expanded AST is the first public compiler projection. It records the package
after include resolution and function expansion while retaining authoring
provenance and graph structure.

Inspect it with:

```bash
cargo run -p gewyc -- frontend dsl/http_request_path.gewy --json
```

`FrontendReport` is a report model for this stage. The underlying Rust parser
AST is not a stable public ABI and must not be serialized or consumed directly
by external tooling.

## Binding IR v1

Binding IR is the executable semantic compile target. `TemplateBinding` owns
the effective template, fragments, window, parameters, evidence overrides,
program model, and reason profile after source composition has been resolved.

Inspect it with either form:

```bash
cargo run -p gewyc -- binding dsl/http_request_path.gewy --json
cargo run -p gewyc -- dsl/http_request_path.gewy --emit binding --json
```

Binding IR is not eBPF bytecode. It is the stable semantic input to validation,
diagnostics, runtime planning, and later materialization.

## Analysis IR v1

Analysis IR projects Binding IR into explicit program and reason models and
adds supportability facts from diagnostics. It answers what behavior was
materialized and whether the selected fragments can support each rule.

Inspect it directly with either form:

```bash
cargo run -p gewyc -- ir dsl/http_request_path.gewy --json
cargo run -p gewyc -- dsl/http_request_path.gewy --emit ir --json
```

`gewyc explain --focus ir` remains the troubleshooting view that embeds
Analysis IR beside frontend-to-lowering deltas and explanatory notes. It is not
a separate IR stage.

The compact `gewyc_ir_snapshot` output is an archival projection of Analysis
IR v1. It carries the same `analysis_ir` stamp and intentionally omits full
rule detail; it is not a fourth compiler stage.

## Canonical IR Fingerprints

`gewylang-ir` provides deterministic fingerprints for `BindingReport`,
`IrReport`, and each `IrModelReport`. The text representation is:

```text
sha256:v1:<64 lowercase hexadecimal characters>
```

The corresponding `gewyc` JSON field is an object with `algorithm`,
`encoding_version`, and `digest`. Binding and direct Analysis IR outputs use
`payload.fingerprint` and covers the complete public `BindingReport`
projection. An archival history snapshot uses
`payload.source_ir_fingerprint`, because that value covers the complete source
Analysis IR rather than only the compact snapshot fields.

Fingerprint encoding v1 is domain-separated by language id, syntax version,
stage id, stage version, and projection kind. It uses explicit variant and
optional-value markers, fixed-width integers, and length-prefixed UTF-8 fields.
It covers ordered Binding IR values and every ordered Analysis IR rule field,
including supportability data. This makes same-shape changes to predicates,
narratives, dedupe behavior, or evidence support visible to release and cache
tooling.

Fingerprints identify exact IR content. They are not signatures and do not
prove who produced an artifact. Authenticity still belongs to signed release
provenance. A change to the canonical fingerprint encoding increments its
`encoding_version`; it does not by itself change Syntax v1 or an IR stage
version. The crate pins encoding v1 with golden vectors so implementation drift
fails tests instead of silently changing artifact identities.

## Structural IR Invariants

`gewylang-ir` validates complete values without consulting the Gewyvern
runtime or fragment registry. Invariant contract v1 rejects malformed identity
fields, duplicate set-like values, fragment references outside the declared
fragment set, unknown evidence/diagnostic tiers, invalid model-kind and
operation shapes, non-contiguous rule indices, incomplete phase-kind context,
missing facts that were not required, and support flags that disagree with
missing facts or unsupported payload offsets.

`CompilerStageProjections::validate_invariants` additionally checks that
Binding IR, available diagnostics, and Analysis IR agree on template identity,
fragment order, model presence, model identity, operation, rule count, and
rule-level supportability fields. A host diagnostics error remains a host
error; the validator does not invent diagnostics or mistake an unavailable
projection for malformed IR.

`validate_binding_analysis_ir` applies the same structural and cross-stage
checks to an independently loaded Binding/Analysis pair without requiring a
diagnostics host. Snapshot consumers must use this boundary before treating two
stage documents as one compile.

Every violation carries a stable `GEWYLANG-IR-*` code, a field path, and a
detail capped at `512` UTF-8 bytes. Validation accumulates at most `256`
deterministic violations and marks a report when more were omitted.
`project_compiler_stages_checked` converts that report into
`IrValidationErrors` and releases no projections when any invariant fails.
`gewyc` uses this checked entry point and reports projection drift as a
validation finding rather than panicking, normalizing the value, or exposing
an inconsistent partial IR set.

## Standalone IR Wire v1

The independent crate also owns a strict JSON exchange envelope for complete
Binding IR and Analysis IR values. Its normative schema is
[`gewylang-ir-wire-v1.schema.json`](contracts/gewylang-ir-wire-v1.schema.json).
This codec is deliberately separate from the presentation-oriented outer
`gewyc` JSON envelope. The following shape abbreviates the stage-specific
payload and is not itself a complete decodable document.

```json
{
  "wire_format": "gewylang-ir-json",
  "wire_version": 1,
  "language_contract": {
    "language": "gewylang",
    "syntax_version": 1,
    "stage": "analysis_ir",
    "stage_version": 1
  },
  "fingerprint": {
    "algorithm": "sha256",
    "encoding_version": 1,
    "digest": "<64 lowercase hexadecimal characters>"
  },
  "payload": {}
}
```

Use `encode_binding_ir_json` / `decode_binding_ir_json` or
`encode_analysis_ir_json` / `decode_analysis_ir_json`. Encoders first validate
the source value and emit deterministic compact JSON. Decoders fail closed in
this order:

1. Reject documents larger than `16777216` bytes before JSON parsing.
2. Reject malformed JSON, unknown fields, duplicate fields, missing fields,
   and incompatible scalar types.
3. Match wire format/version and all four language-contract fields exactly.
4. Match fingerprint algorithm/encoding and recompute the complete payload
   digest.
5. Apply the stage's structural invariants to the fingerprint-verified content.

The size budget limits untrusted decoder allocation; it is independent of the
source graph budget. Wire v1 preserves all ordered IR fields and does not
silently fill, reorder, or normalize values. A Binding envelope cannot be read
as Analysis IR. The embedded digest detects accidental or unkeyed content
drift but remains a fingerprint, not an authenticity signature. Wire error
details are capped at `512` UTF-8 bytes so hostile values cannot become
unbounded log records.

## Typed IR Diff v1

Diff contract v1 turns exact fingerprint inequality into deterministic typed
changes. `diff_binding_ir` and `diff_analysis_ir` compare in-memory stage
values; `diff_binding_ir_json` and `diff_analysis_ir_json` first apply the full
strict wire decoder, including contract matching, fingerprint recomputation,
and structural validation. `diff_compiler_ir` accepts two Binding/Analysis
pairs and rejects either side unless `validate_binding_analysis_ir` proves that
the pair is coherent.

Every retained `IrChange` carries a stage, fixed field path, change kind
(`added`, `removed`, `modified`, or `reordered`), semantic impact, and bounded
before/after previews. The report derives one maximum-severity compatibility
class:

| Class | Meaning |
|---|---|
| `identical` | Every compared field is equal; both stage fingerprints match. |
| `analysis_only` | Only narrative, reason-model, evidence, or supportability information changed; executable content is unchanged. |
| `execution_change` | Stable identities remain comparable, but executable configuration or program-rule semantics changed. |
| `incompatible` | Template/model identity or a top-level optional/variant shape changed; consumers must not correlate or reuse the snapshots automatically. |

Binding fragments, window values, program operation/rule count, and fragment
parameters are execution-impacting. Evidence overrides and declarative reason
rule counts are analysis-impacting. In Analysis IR, program predicates,
signals, dedupe, module, and phase fields are execution-impacting; narratives
and all supportability fields are analysis-impacting. Reason-model rule content
is analysis-impacting, while model identity and kind remain incompatible.

Each stage retains at most `256` changes and each value preview at most `256`
UTF-8 bytes. Preview serialization stops at the limit rather than allocating a
complete untrusted value first. Classification still examines every field
after the retained list fills, so truncation cannot hide a later, more severe
change. A future field missed by the v1 visitor falls back to `incompatible`
instead of being reported as identical.

Diff classification is payload policy, not provenance, authorization, or
semantic-version negotiation. It does not alter Syntax v1, Binding IR v1,
Analysis IR v1, fingerprint encoding v1, or wire JSON v1 bytes.

## Runtime Projections Are Separate

Runtime `attach_plan`, materialized eBPF state, and export `protocol_ir` are
downstream runtime or export projections. They are not GewyLang compiler IR
stages and must not use an `expanded_ast`, `binding_ir`, or `analysis_ir` stamp
unless they are embedding one of those payloads unchanged.

In particular, export `protocol_ir` classifies the protocol-facing result of a
lowered flow. Its name does not make it a replacement for Binding IR or
Analysis IR.

## Observation Lowering

`observe` is an additive named pipeline call using the existing call grammar.
It requires a compiler with this step in its vocabulary. For older tools,
write the [equivalent separate rules](gewylang-style.md#rules). The compiler
validates both host signals at their original columns, charges two semantic
steps and emits the existing program and reason assignments. A source graph
can show fewer calls; equivalent bindings and analysis rules retain the same
order and fingerprints. No new wire field or stage version is needed.

`gewylang_ir::observation_phases` resolves a borrowed view of emitting rules
using roles supplied by the host. It rejects missing scopes, duplicate roles,
ambiguous phase names and cross-module pairs. It does not infer roles from
human-readable phase names, decode packet bytes or assert transaction success.

## Completion Policies

The optional `program_model.completion` in Binding IR and Analysis IR
is the canonical label of the single expanded policy:
`sequence:flow:phase1:phase2`, `sequence:socket:phase1:phase2` (additional
phases follow in order), `transaction:coalesce`, `transaction:ambiguous` or
a branch label as described below.
Both projections must agree. A reason model cannot carry this field.
Analysis IR also checks named phase references for sequences and branches. The semantic
host validates message roles and protocol-specific compatibility.

Transaction labels optionally append `:drain_known` to either retry policy,
for example `transaction:ambiguous:drain_known`. The source keyword
`overflow: :stop` and omission produce the same original two-part label;
an explicit `:stop` suffix is not canonical wire input. Changing only
overflow behavior changes both execution fingerprints.

An explicit transaction key appends `:+field,field,...` after the optional
overflow suffix. For example, `transaction:coalesce:drain_known:+id,port`
has two fields. The compiler sorts names in ASCII order; readers reject
empty, repeated, unsorted or more than four names. Omitting the step keeps
the old label. An explicit field set changes execution identity, even if
it matches today's host defaults. Reordering the same fields does not.

Bind `TransactionKeyPlan` once against the host's required and optional
selectors. Use `project` for each valid observation, within the host's
transport scope. A selector supplies an unsigned integer or up to 512
opaque bytes. A missing or oversized component cannot produce a key.
Component boundaries and types are significant; raw values have no IR
or report encoding. Use the same plan for both directions.

After the optional key, transaction labels can append up to 16
`:>request,reply,action` segments with an optional fourth field for the
pair's threshold in milliseconds. The action is `complete` or `consume`.
For example, `transaction:ambiguous:+id:>ask,ok,complete,50:>ask,other,consume`
requires a program timeout of at least 50 ms. Use canonical positive
decimal integers without a sign or leading zeros.
Canonical order is by the pair (request, reply), not the joined text or the
action. Readers reject duplicates and noncanonical order. A changed action or threshold
changes the execution fingerprint. Omission leaves the original label intact.

An optional `:~request,reply,next_request,field` segment declares one
`follow` rule. It requires timing and an explicit table containing both the
source pair and a row for the successor request. The host must validate
projection availability. Changing the rule changes execution identity,
not probe requirements. No observed marker is part of the label.

If present, append `,timeout_ms=N` then `,max_rounds=M` to that same
segment, in this canonical order regardless of source keyword order.
Both values use unsigned decimal without leading zeroes. The chain
timeout must be positive, fit signed 64-bit milliseconds and fit the
binding window. It is independent of `program_model.timeout_ms`.
The 2..64 round bound leaves space to observe the first excess request.
Omitted limits leave old labels and fingerprints unchanged.

Optional [chain assertions](dsl-reference.md#chain-assertions) follow that
segment in canonical order: `:!terminal,name,...` (sorted unique names),
then up to 16 distinct `:!path,rounds,terminal` segments sorted by numeric
round count then name, then `:!latency,total_ms=N,wait_ms=W,gap_ms=G`
(omit unset keywords). The single continuation rule fixes all replies but
the last, so the path representation is lossless. Counts and positive
budgets use canonical decimal; budgets must fit the binding window.
Assertions affect execution identity but not capture requirements. An
absent assertion set has no suffix or result object.

Bind `TransactionReplies` once with the host's compatible message pairs.
Explicit tables must cover the catalog exactly and can only narrow the
selectable outcomes. With no rules, selectable pairs default to complete,
other compatible pairs to consume. Feed all compatible observations, not
only those shown in the current view. `resolve` uses the same pending map
and timestamp check as ordinary replies. It preserves incompatible requests,
retires compatible ones and returns metadata only for complete pairs.

For a timed table, construct one collector with `TransactionReplies::timing`
per window. Call `resolve_timed` **instead of** `resolve`, including after
the first selected result. Call `TransactionReplies::finish_timing` once per
fully scanned flow before finishing the collector. The same match both
retires the request and assigns a sample to one terminal. An unanswered
request uses the program threshold, not the shortest terminal threshold.
See [reply statistics](export-format.md#reply-statistics).

For `follow`, use `TransactionReplies::rounds` per flow instead of directly
driving `Transactions`. Supply an optional `RoundMarker` to `request` and
`resolve` with an equality scope, round identifier and 1..512 opaque bytes.
Only a matched source reply opens a slot. A successor must have a different
identifier, the same scope and bytes, and a nondecreasing timestamp.
Call `finish_timing` on the rounds matcher to finalize the links after
all competing observations. Parent references only point backwards.
At most 64 distinct scoped markers are retained per flow, including spent
or disputed markers. Overflow discards that flow's links and sets
`follow.truncated` without discarding ordinary timings.

The rounds matcher also finalizes [chain statistics](export-format.md#chain-statistics)
in the same traversal. Preserve the distinction between no incoming marker
and a present but unusable marker: a missing predecessor must not reset
the start clock. The host passes no marker for an initial request and may
project an empty slice for conflicting marker attributes. The runtime
never links an empty slice. It uses only caller-supplied event times and
does not retain or export a list of timestamps.

Pass the resolved `TransactionPolicy` to `Transactions::new`. A new key
beyond the 64-key capacity returns `Progress::LimitExceeded`. Stop this flow
unless `is_draining()` is true. When draining, admission stays closed even
after a reply frees a slot. Known keys retain their original retry policy.
For timed transactions, mark a stopped scan truncated without finalizing
unresolved keys; `finish_timing` handles truncation for drained scans.
Never infer admission policy from the name of a protocol.

Branch labels start with `branch:flow` or `branch:socket`. Socket branches
may append `:+field,field,...` (1..4 unique names in ASCII order). Next come sorted
`?phase` segments, then `~min-max=phase,phase,...` blocks sorted by first
phase, then `@variable=phase,field` sorted by variable and
`!phase=field,op,variable` sorted by (phase, field, variable), then
sorted `terminal=phase,phase,...` segments, all
colon-separated. Example: `branch:flow:?wait:no=ask,wait,reject:ok=ask,wait,accept`.
Sorting uses ASCII name order, never path order. The reader reconstructs the
same bounded prefix tree as the compiler and rejects noncanonical encodings.
Changing declaration order alone does not change a fingerprint.
`BranchMachine` receives the stages emitted by **one fact per call** and
returns at most one terminal and the zero-based stage indices that prove it.
The caller supplies key and ordering; the language never parses packet bytes.

`BranchMatcher::observe_with_fields` accepts a host lookup from
(phase, field) to `Option<u64>`. The host checks field availability and
type compatibility at binding time; the portable IR validates names, scope,
limits and operators. Plain `observe` supplies no fields. A missing projection
cannot satisfy a guard. Only the selected transition writes cursor registers.
Changing the operator changes the execution fingerprint; runtime register
values are not part of the label or outcome.

For a partitioned plan, the host must project the same key fields on all
stages emitted by a single fact. Collect each returned outcome in order and
pass the entire slice to `finish_timings`. The key augments the caller's
socket identity rather than replacing it. `branch:socket:+id,stream:ok=ask,reply`
and `branch:socket:+id:ok=ask,reply` have different execution fingerprints.

**Capture boundary.** Branch cursors and timing run in user space over the
retained facts. The Linux UDP producer selects hooks, maps and sampling
independently of these steps. Changing only the partition declaration
does not request additional packet bytes or change the attach plan. This
is not a live-reload API. A future reload must distinguish capture settings
from analysis identity, rebuild or isolate state across changed analysis
generations, and check capture compatibility before reusing a producer.

For example, `branch:socket:~1-3=ask,page:done=ask,page,end` compiles into
seven consuming states plus a root. Rounds are unrolled into distinct states;
only complete rounds within bounds can reach `end`. The canonical IR stores
the bounds, not the transition table. Changing a bound changes the execution
fingerprint. Analysis IR rejects deduplication on phases used more than once.

This is an additive field for programs using the new steps. Programs without
a declaration omit it and keep their original fingerprint encoding. When
present, a reserved u128::MAX marker and the policy text precede the rule
count. Policy changes are execution differences. Older strict wire readers
reject the new field; use a matching compiler and reader rather than dropping
the constraint or trusting an old fingerprint.

## Timing Projection

`program_model.timeout_ms` is optional, paired with a sequence, branch or transaction
and identical in Binding and Analysis IR. The binding window bounds it.
Changing it is an execution difference. The fingerprint encoding adds
a reserved u128::MAX - 1 marker and the millisecond value after completion
and before the rule count, only when present. Untimed fingerprints and
payloads are unchanged. Older strict readers must be updated for timed models.

The language IR exposes `WindowProfile::at`, `EventWindow::outside` and
`TimingCollector` and `BranchTimingCollector`. They operate on caller-supplied event timestamps. The
host supplies packet facts, transaction field projections and the freeze horizon, not
the timeout classification or percentile calculation.

A timed branch uses the same completion label and matching cursor as its
untimed counterpart. Supply the selected outcome and a stage-index lookup
to `BranchMatcher::finish_timing` once per flow, then finish the window's
collector. The collector groups durations by terminal, and pending starts
by the last phase where their paths are known. It does not run a second
matcher. See [branch statistics](export-format.md#branch-statistics).

## Versioning Rules

Increase `syntax_version` when a change alters canonical accepted grammar or
the meaning of valid source in a way that requires consumers or generators to
adapt.

Increase only the affected `stage_version` when a change alters that stage's
required fields, invariants, or semantic meaning while source syntax remains
compatible.

Do not increase either version for:

- internal Rust type or module refactoring
- parser or lowering performance work
- additive presentation notes outside the stage contract
- a renderer change that preserves the same machine fields and meanings

Additive machine fields may retain the current stage version only when old
consumers can ignore them safely and all existing required meanings remain
unchanged. Removing, renaming, or reinterpreting a required field needs a stage
version bump.

## Compatibility Rule

A consumer should fail closed on an unknown `language`, `syntax_version`,
`stage`, or `stage_version` unless it has an explicit compatibility adapter.
It may ignore unknown additive fields after the contract stamp has been
accepted.

The outer `gewyc` `schema_hint.schema_version` versions the renderer envelope.
It does not replace the language contract: envelope schema and language-stage
semantics evolve independently.

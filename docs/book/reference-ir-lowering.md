# Reference: IR Lowering Contract

Use this page when you need the field-level contract for how GewyLang Binding
IR is projected into Analysis IR, and how that shape is reported by `gewyc ir`
or the embedded `gewyc explain --focus ir` view.

This page is not a tutorial. It is the exact lookup shelf for:

- what the lowering step is responsible for
- which lowered model surfaces exist today
- which fields are intended to be stable enough for tooling and review
- how to read `ir_lowering_delta` and per-model lowered summaries

Read this alongside:

- [GewyLang language and IR contract](../gewylang-contract.md)
- [DSL overview](../dsl.md)
- [`gewyc` JSON](../gewyc-json.md)
- [Gewy to runtime](explanation-gewy-to-runtime.md)

## What Lowering Means Here

In the current pipeline, lowering is the step that turns front-end package and
function structure into explicit rule-bearing models.

At a high level:

```text
.gewy package (Syntax v1)
  -> private parse representation
  -> Expanded AST v1
  -> Binding IR v1 (TemplateBinding)
  -> Analysis IR v1 (IrReport)
  -> diagnostics / runtime planning / export-facing behavior
```

Lowering does not mean:

- generating eBPF
- inventing new fragment capabilities
- bypassing fragment-support validation

Lowering does mean:

- selecting the effective template/program shape
- materializing explicit program rules
- materializing or selecting the reason-model shape
- preserving enough structure to explain modules, phases, and support state

## Dynamic Text Ownership

Lowered template, fragment, window, program-model, reason-model, static
narrative, and fragment-parameter identifiers own their source text. They do
not extend parser input lifetimes with leaked `&'static str` values, so repeated
compilation of model-generated packages can release those dynamic strings
normally. This is an internal lifetime guarantee: DSL spelling, lowered values,
and export JSON remain unchanged.

Canonical modules now lower into source-located assignments and build
`TemplateBinding` directly. They no longer generate and reparse a legacy text
document. Assignment values also lower directly into owned IDs, numeric window
fields, `FragmentParamValue`, `EvidenceTier`, `ProgramRule`, and `ReasonRule`;
the removed field-level codecs no longer assemble and split composite strings.
Export attach descriptors, hookpoints, map names, and parameter keys also own
decoded text. Replaying exports with custom fragment registries therefore does
not require extending input lifetimes or leaking strings, while the export JSON
shape remains unchanged.

## Analysis IR Model Surfaces

Analysis IR v1 can expose two lowered model surfaces:

### `program_model`

The lowered program-facing rule model.

This is the main answer to:

- what behavior did this package lower into?
- how many program rules exist?
- which module and phase names were materialized?

Expected shape:

- `id`
- `kind`
- `rules`
- `operations`
- rule-level `module`
- rule-level `phase`
- rule-level `phase_kind`
- support state from diagnostics

### `reason_model`

The lowered reason-facing explanatory model.

This may be either:

- `builtin_reason_profile`
- `declarative_reason_model`

This is the main answer to:

- where explanatory narratives are coming from
- whether reasoning is built-in or declarative
- whether the lowered reason path tracks the same module/phase surface as the
  program path

## Lowering Responsibilities

The current lowering layer is expected to preserve these properties:

1. Front-end structure remains explainable after lowering.
2. Lowered rules remain attributable to a module and phase story.
3. Diagnostics can still answer whether each lowered rule is supportable from
   the chosen fragment set.
4. Program and reason surfaces can be inspected separately.

The lowering layer is not expected to preserve every source-level spelling or
editor-oriented formatting detail.

## Direct And Embedded Inspection

For the direct Analysis IR surface, use:

```bash
cargo run -p gewyc -- ir dsl/http_request_path.gewy
```

For machine-facing inspection, use:

```bash
cargo run -p gewyc -- ir dsl/http_request_path.gewy --json
```

The equivalent emit form is:

```bash
cargo run -p gewyc -- dsl/http_request_path.gewy --emit ir --json
```

Use `gewyc explain --focus ir` when you also need the frontend lowering delta,
shape notes, and troubleshooting context around the same Analysis IR.

For the deliberately compact archival form, use:

```bash
cargo run --bin gewyc_ir_snapshot -- dsl/http_request_path.gewy --json
```

The direct IR view is the preferred surface when you need:

- protocol review
- IR evolution work
- lowered rule-count comparisons
- supportability inspection without reading the entire diagnostics report first

## Text Contract Candidate

The text form is intended to stay structured enough for human review and light
shell parsing.

Important current line families include:

- `program_model=...`
- `program_model_operation=...`
- `reason_model=...`
- `phase=... phase_kind=...`
- `ir_delta.frontend_*`
- `ir_delta.lowered_*`
- `ir_delta.model.program_model.*`
- `ir_delta.model.reason_model.*`

The new per-model lowered summary lines intentionally give a compact contract
for each lowered model:

- `ir_delta.model.<label>.id`
- `ir_delta.model.<label>.kind`
- `ir_delta.model.<label>.rules`
- `ir_delta.model.<label>.supported_rules`
- `ir_delta.model.<label>.unsupported_rules`
- `ir_delta.model.<label>.modules`
- `ir_delta.model.<label>.phases`

Where `<label>` is currently one of:

- `program_model`
- `reason_model`

## JSON Contract Candidate

The JSON form is the better choice for editor tooling and review automation.

The Analysis IR report currently centers on:

- `fingerprint`
- `program_model`
- `reason_model`
- `ir_lowering_delta`
- `model_compare`
- `history_snapshot`
- `ir_shape_note`

Within `ir_lowering_delta`, the current compact compare view includes:

- front-end counts
- lowered rule counts
- supported and unsupported rule counts
- lowered module names
- lowered phase names
- lowered phase kinds
- `lowered_models`

`lowered_models` is the structured per-model summary list. Each entry currently
contains:

- `label`
- `id`
- `kind`
- `rule_count`
- `supported_rule_count`
- `unsupported_rule_count`
- `modules`
- `phases`

This makes it possible to answer both of these questions without scanning the
full rule list:

1. Did the front-end lower into the model shape I expected?
2. Did the lowered `program_model` and `reason_model` stay aligned?

### Canonical fingerprints

Binding IR and Analysis IR expose a deterministic `fingerprint` object with:

- `algorithm = "sha256"`
- `encoding_version = 1`
- a 64-character lowercase hexadecimal `digest`

The Analysis IR fingerprint covers the ordered fields of the **report**,
including predicate summaries and supportability, not only rule counts. Each full `program_model` or
`reason_model` also carries its own independently domain-separated fingerprint.
Use these values for report cache keys, exact report identity, and fast change
detection before requesting a field-level diff. Do not use them as signatures
or proof of artifact origin.

### Comparing predicate operands

To locate a change rather than just detect it, compare a candidate source with
a baseline. Both sources are compiled independently; no collector is started:

```bash
gewyc ir candidate.gewy --predicates --against baseline.gewy --json
```

The `gewyc.ir.predicates.diff` payload identifies the baseline as
`before_fingerprint` and the candidate as `after_fingerprint`. Each change has
a `kind` (`added`, `removed`, or `modified`) and a JSON Pointer relative to
the predicates object, e.g. `/program/5/args/first_byte_value`. Arrays are
compared by position, not by inferred rule identity. Added or removed subtrees
are listed once. At most 256 changes are returned; `truncated: true` means
at least one additional difference was omitted. An empty list means identical
lowered predicates, not identical programs. Differences are a successful
inspection (exit 0); a compilation failure returns 1, a usage error 2.

```sh
gewyc ir dsl/mqtt_publish_path.gewy --predicates --json
```

Use this opt-in view on validated source bindings when comparing match
conditions rather than display summaries. For example, changing the expected
MQTT byte from `0x40` to `0x50` at the same offset can leave Analysis IR v1
unchanged. Here the lowered `first_byte_value` and `predicate_fingerprint`
both change. Text mode prints just the fingerprint. There is no decoder from
a v1 summary to this view: omitted operands cannot be recovered.

The JSON surface `gewyc.ir.predicates` keeps program and reason predicates
separate. Missing models are null; a built-in reason profile is identified
by name rather than expanded. Each predicate has a snake-case `kind` and,
when applicable, typed `args` (including ports, direction, masks, values,
byte sequences and nested All/Any children). Rule positions are array indices.

For `sha256:predicate-v1:<hex>`, hash the UTF-8 domain
`gewylang/predicates/v1` followed by one NUL byte and the compact UTF-8 JSON
of the `payload.predicates` field alone. Recursively sort object keys and preserve
all array order. This identifies the **structure of the lowered predicates**,
not mathematical equivalence or complete application behavior. For example,
rule reordering can change the fingerprint; changing only a narrative,
signal or fragment configuration does not. Use the v1 reports alongside it
when comparing those fields. Wire v1 and archived report fingerprints are
unchanged.

### Structural validation

`BindingReport::validate_invariants`, `IrReport::validate_invariants`, and
`DiagnosticsReport::validate_invariants` are product-independent checks for
malformed stage values. `CompilerStageProjections::validate_invariants` adds
cross-stage identity, shape, and rule-support checks. Use
`project_compiler_stages_checked` at a host boundary so invalid projections are
returned as stable `GEWYLANG-IR-*` violations before any report is published.

### Typed compatibility diff

Use `diff_binding_ir` or `diff_analysis_ir` after loading trusted in-memory
values. For standalone artifacts, prefer `diff_binding_ir_json` and
`diff_analysis_ir_json`: both sides are size-checked, strictly decoded,
fingerprint-verified, and invariant-validated before comparison. To compare a
complete compile, pass both coherent stage pairs to `diff_compiler_ir`.

The resulting `IrStageDiff` contains exact before/after fingerprints, bounded
typed field changes, a truncation marker, and one of `identical`,
`analysis_only`, `execution_change`, or `incompatible`. The aggregate
`CompilerIrDiff` takes the more severe Binding/Analysis class. Diff contract v1
keeps at most 256 field changes and 256 UTF-8 bytes per value preview while
continuing to evaluate the full compatibility class.

Validation does not normalize input and does not treat an unavailable host
diagnostics result as malformed IR. This keeps host failures distinct from
contract corruption while ensuring a present diagnostic projection exactly
matches the supportability fields in Analysis IR.

### Standalone wire exchange

Tools that should not link the Gewyvern runtime can exchange complete stage
values with `gewylang-ir-json` wire version `1`. The strict encoder/decoder
APIs cover Binding and Analysis IR, carry the language-stage stamp and
canonical fingerprint, reject unknown fields, and apply a `16777216` byte
input limit before parsing. See the
[normative JSON Schema](../contracts/gewylang-ir-wire-v1.schema.json) and the
[language/IR contract](../gewylang-contract.md#standalone-ir-wire-v1).

This wire document is not the same contract as a `gewyc` renderer envelope:
the standalone form is a minimal interchange boundary, while `gewyc` adds
status, summaries, compatibility fields, and operator guidance.

### `protocol_ir`

Runtime export bundles now include a compact protocol-facing IR summary named
`protocol_ir`.

This is a downstream runtime/export projection, not a GewyLang compiler stage.
It therefore does not replace or advance the `analysis_ir` contract version.

This is derived from the lowered program flow operation and the current
protocol-surface registry. It lets downstream tools ask "which protocol family
did this lowered flow become?" without re-reading package manifests or
reconstructing alias rules.

For [Cassandra, MongoDB and SQL Server](../protocol-capability-map.md#database-packet-evidence),
the selected operation in `program_flows` is not sufficient. A matching
packet phase must occur in that flow before the operation appears in
`protocol_ir`. A route without a reply remains visible in the flow.
Reading an archived bundle preserves its original classification.

[Kafka, AMQP and ZooKeeper](../protocol-capability-map.md#broker-and-coordination-evidence)
also require operation-specific evidence. For an ordered path, the phases
must occur in order within one program flow. The presence of both phases
on different flows or in reverse order does not qualify the path.

Each `protocol_ir` entry currently keeps:

- `operation`
- `protocol`
- `entry`
- `default_entry`
- `selected_is_default`
- `sibling_entries`
- `cluster_key`
- `cluster_label`
- `shelf_key`
- `shelf_label`
- `semantics_category`
- `operator_focus`
- `typical_signal`

The field is additive and optional for older exported JSON. New exports should
preserve it through JSON round-trips and replay so orchestration, UI panels,
and release snapshots can consume the same protocol classification surface.

### `history_snapshot`

`history_snapshot` is the deliberately compact archival projection of Analysis
IR. It carries the same `analysis_ir` contract stamp and is not a separate
compiler stage.

It is meant for:

- minor-line release notes
- contract review diffs
- future snapshot tooling that wants a smaller, version-record-friendly shape

Its current shape mirrors the stable parts of the IR view:

- `source_ir_fingerprint`
- `template_id`
- `operation`
- `program_model`
- `reason_model`
- `model_compare`

Each model snapshot currently keeps:

- `id`
- `kind`
- `rule_count`
- `supported_rule_count`
- `unsupported_rule_count`
- `modules`
- `phases`

This is intentionally narrower than the full rule list. It exists so later
historical records can say "this was the lowered shape of the line" without
copying every rule-level detail into the archival layer. The
`source_ir_fingerprint` still identifies the complete Analysis IR that produced
the snapshot, even when summary counts are unchanged. It does not identify
predicate operands omitted from that IR; use the separate predicate view above.

If you want a Markdown-ready block for a release-history page, the repository
also carries:

```bash
scripts/history/render_minor_line_ir_snapshot.sh \
  --title "v0.15.x IR Baseline" \
  amqp-publish=protocols/amqp/publish/main.gewy
```

## Stability Guidance

For the `0.13.*` baseline and the current `2.10.x` maturity track, the intended
practical stability is:

- the existence of focused IR inspection is deliberate
- the distinction between `program_model` and `reason_model` is deliberate
- module/phase/phase-kind visibility is deliberate
- `ir_lowering_delta` as a compact compare surface is deliberate
- `model_compare` as the direct program-vs-reason alignment summary is deliberate
- `history_snapshot` as the archival lowered-shape summary is deliberate
- `lowered_models` as a per-model summary surface is deliberate
- `protocol_ir` as the runtime/export protocol classification surface is deliberate
- deterministic Binding IR, Analysis IR, and model fingerprints are deliberate
- fail-closed stage and cross-stage invariant validation is deliberate
- strict, bounded standalone Binding/Analysis IR wire exchange is deliberate

Still evolving:

- exact note wording in `ir_shape_note`
- incidental ordering if new additive summaries are introduced
- how much auxiliary metadata each full rule entry carries

Tooling should prefer:

- explicit JSON fields
- explicit text keys beginning with `ir_delta.`

Tooling should avoid depending on:

- prose wording around the summaries
- whole-line ordering when additive fields would still preserve key names

## Review Checklist

When reviewing a protocol or IR change, start here:

1. Did the expected `program_model` appear?
2. Did the expected `reason_model` appear?
3. Do the lowered `modules` and `phases` match the intended package shape?
4. Are supported and unsupported counts what the fragment inventory implies?
5. If the reason model is declarative, does it still track the same lowered
   path shape as the program model?

If one of those answers is unclear, the change is usually not yet documented
or explained well enough.

## Non-Goals For This Page

This page does not attempt to replace:

- the full `gewylang` syntax reference
- the JSON field-by-field `gewyc` output guide
- the runtime/export contract notes

It exists to keep the lowered IR shape legible as a first-class project
surface instead of leaving it spread across parser notes, diagnostics notes,
and protocol examples.

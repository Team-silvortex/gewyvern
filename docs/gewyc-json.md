# gewyc JSON Surfaces

Use this page when you need the machine-facing contract for `gewyc` output.

This is the reference shelf for the current JSON surfaces, not a tutorial.

Read this page when the question is:

- what does `gewyc ... --json` return right now?
- which top-level groups are stable enough to consume?
- how should a tool read `summary`, `focused_report`, `status`, or `counts`?
- where is the same information repeated for compatibility?

Read these companion pages beside it:

- [docs/gewylang-contract.md](gewylang-contract.md)
- [docs/dsl.md](docs/dsl.md)
- [docs/dsl-syntax.md](docs/dsl-syntax.md)
- [docs/gewyc-field-contract.md](docs/gewyc-field-contract.md)
- [docs/gewyc-sample-index.md](docs/gewyc-sample-index.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
- [docs/machine-contract.md](docs/machine-contract.md)
- [docs/surface-stability.md](docs/surface-stability.md)

Representative fixture snapshots for this page:

- [docs/fixtures/gewyc_envelope_udp_process_debug.json](docs/fixtures/gewyc_envelope_udp_process_debug.json)
- [docs/fixtures/gewyc_findings_parse_failure.json](docs/fixtures/gewyc_findings_parse_failure.json)
- [docs/fixtures/gewyc_frontend_udp_process_debug.json](docs/fixtures/gewyc_frontend_udp_process_debug.json)
- [docs/fixtures/gewyc_ir_udp_process_debug.json](docs/fixtures/gewyc_ir_udp_process_debug.json)
- [docs/fixtures/gewyc_stages_udp_process_debug.json](docs/fixtures/gewyc_stages_udp_process_debug.json)
- [docs/fixtures/gewyc_explain_validation_udp_process_debug.json](docs/fixtures/gewyc_explain_validation_udp_process_debug.json)
- [docs/fixtures/gewyc_explain_parse_failure.json](docs/fixtures/gewyc_explain_parse_failure.json)
- [docs/fixtures/gewyc_explain_validation_failure.json](docs/fixtures/gewyc_explain_validation_failure.json)

## Scope

This page covers the JSON emitted by the compiler-facing `gewyc` surfaces:

- [`catalog`](#catalog-surface) (no source input)
- [`preflight`](#preflight-surface) (JSON draft, no source input)
- [`generate`](#generate-surface) (JSON draft to verified source)
- `frontend`
- `binding`
- `diagnostics`
- `findings`
- `stages`
- `envelope`
- `explain`
- `ir`

This page does not define the runtime API under `--serve`.

## JSON Wrapper

Every current `gewyc ... --json` surface now uses one shared top-level wrapper:

```json
{
  "surface_id": "gewyc.frontend",
  "schema_hint": {
    "family": "gewyc",
    "surface": "frontend",
    "schema_version": 1
  },
  "contract_hint": {
    "stability": "candidate",
    "compatibility": "grouped_payload_preferred",
    "legacy_fields": "retained_in_payload"
  },
  "payload": {
    "...": "surface-specific body"
  }
}
```

Read the wrapper in this order:

1. `surface_id`
2. `schema_hint.family`
3. `schema_hint.surface`
4. `schema_hint.schema_version`
5. `contract_hint`
6. `payload`

Wrapper meaning:

- `contract_hint.stability = "candidate"`
  Stable enough for real consumers in the sealed `1.0.0` line.
- `contract_hint.compatibility = "grouped_payload_preferred"`
  New consumers should read grouped objects under `payload` first.
- `contract_hint.legacy_fields = "retained_in_payload"`
  Flat compatibility fields may still exist inside `payload`.

The examples below describe the structure inside `payload`.

## Design Rule

The current JSON direction follows one simple rule:

1. add structured groups first
2. keep older flat fields during the tightening line
3. let callers migrate toward grouped reads
4. remove compatibility duplicates only in a clearly announced later line

## Stable Reading Heuristic

For most surfaces, read in this order:

1. `surface_id`
2. `schema_hint`
3. `contract_hint`
4. `payload.language_contract` when the surface represents a language stage
5. `payload.fingerprint` when the language stage exposes exact content identity
6. `payload.summary`
7. `payload.status`
8. `payload.counts`
9. `payload.analysis`
10. `payload.shape_notes`
11. `payload.excerpts`
12. `payload.report` or legacy flat fields

This keeps scripts resilient even when detail payloads widen.

## Language Stage Stamp

Stage-bearing compiler payloads include `payload.language_contract`:

```json
{
  "language": "gewylang",
  "syntax_version": 1,
  "stage": "binding_ir",
  "stage_version": 1
}
```

Current mappings are:

| Surface | Stage |
| --- | --- |
| `gewyc.frontend` | `expanded_ast` |
| `gewyc.binding` | `binding_ir` |
| `gewyc.ir` | `analysis_ir` |
| `gewyc.ir_history_snapshot` | `analysis_ir` |

The stamp schema is
[`docs/contracts/gewylang-language-contract-v1.schema.json`](contracts/gewylang-language-contract-v1.schema.json).
It versions language semantics independently from the outer
`schema_hint.schema_version` renderer envelope.

## Catalog Surface

`gewyc catalog [all|SECTION [NAME]] [--json] [--out PATH]` queries the
compiler and its built-in host. No source file, installed protocol packages,
live capture, elevated privileges or server are required. Run from the
repository root after [building the CLIs](../README.md#run-it-locally):

```sh
./target/lean/gewyc catalog --json
./target/lean/gewyc catalog types --json
./target/lean/gewyc catalog predicates udp_message_observed --json
./target/lean/gewyc catalog parameters udp_packet_meta_fragment.sample_payload_offsets --json
./target/lean/gewyc catalog transactions coap_get --json
./target/lean/gewyc catalog constraints assert --json
./target/lean/gewyc catalog all --json --out target/gewylang-catalog.json
```

Require `surface_id: "gewyc.catalog"` and `schema_hint.schema_version: 1`.
The payload includes `language`, `syntax_version` and `compiler_version`.
It describes the running build, not the contents of an input file or an
IR stage. Cache per build, not just per syntax version.

- No arguments: `payload.index` maps section names to sorted lists of IDs.
- A section, optionally followed by an exact ID: read
  `payload.sections[section][id]`. Only selected entries are returned.
  IDs have no leading colon. A dot in a parameter ID is part of the key.
- `all`: the same `payload.sections` map with all entries. Prefer focused
  reads for model context. Unknown names, extra arguments or incompatible
  options exit 2 with a diagnostic on stderr and no replacement report.
  Check the exit status before reading an existing `--out` file.

| Section | Entry ID example | Meaning |
| --- | --- | --- |
| `predicates` | `udp_message_observed` | Canonical syntax pattern and raw example before quoting; check `kinds`, `methods` or `qualifiers` where present. |
| `ports` | `coap` | Numeric value for a named port in the predicate grammar, not proof of protocol support. |
| `fragments` | `udp_packet_meta_fragment` | Emitted and required fact **kinds**, plus fully qualified parameter IDs. |
| `parameters` | `udp_packet_meta_fragment.sample_payload_offsets` | Registry `declared_type` versus `accepted_types`. A prefix `0..128` covers offsets 0 through 127. |
| `types` | `phase` | Function parameter kinds. Fragment value types such as `string` are not necessarily valid function annotations. |
| `transactions` | `coap_get` | Paired operation, minimum and optional key fields, allowed retries, timing support, compatible replies, follow marker and sample prefix. |
| `constraints` | `observe` | Step-specific arguments, aliases, prerequisites, limits or exclusions. `after` means a prior step, not necessarily adjacent. |

For predicates with `kinds`, read `requirements_by_kind[kind]`; otherwise
read `requirements`. Match `fact_kinds` to fragment `emits`, then check the
fragment's own `requires`. A `sample_prefix_bytes` of N means offsets
`0..N` (exclusive). For `offsets_from: "qualifiers"`, compute offsets from
the actual byte tests. For `derive_from: "children"`, inspect **all** nested
predicates, including both sides of `any`. These are evidence requirements,
not an assurance that a particular collector supplies those facts.

For example, `transactions.coap_get.key` requires `local_port`,
`coap_message_id` and `coap_token`. Field order does not matter.
`optional` excludes refinements that cannot fit. Opaque key values are
never returned. An empty `replies` array means no explicit reply table;
otherwise omit the table or cover every pair with an allowed action.
`follow: null` means no chain marker for this operation. Only
`constraints.assert` describes the assertion syntax; it does **not** enable
assertions on an operation without a timed `follow`.

Patterns show canonical forms, not every legacy spelling. Consult
[the reference](dsl-reference.md) for detailed restrictions and validate
the actual program with [findings and envelope](gewylang-llm-guide.md#validation-loop).
Catalog membership is not a runtime result or a live-support claim.

## Preflight Surface

`gewyc preflight <draft.json|-> [--json [--patch]] [--out PATH]` checks a proposed
combination against this build's host and completion rules. It never loads
packages, follows includes, attaches probes or writes a source file.
Use the [complete CoAP example](examples/coap-get.preflight.json) or
start with a single predicate:

```json
{
  "fragments": ["sock_lineage_fragment"],
  "observations": [{"pred": "process_bound"}]
}
```

```sh
./target/lean/gewyc preflight docs/examples/coap-get.preflight.json --json
```

Use a regular UTF-8 file or `-` for stdin. Send one JSON object, at most
64 KiB, with no unknown or repeated fields. Names are bare, without `:`.

| Field | Meaning |
| --- | --- |
| `observations` | 1 to 128 objects. `pred` is the raw predicate, at most 4096 bytes and 12 levels of nesting. `stage`, `event` and `narr` default to `none`; `dedupe` defaults to false. Use `mod` with `phase`. Set an emitting stage for each phase in a completion. |
| `fragments` | Up to 32 selected IDs. No implicit selection. Resolve both observation requirements and dependencies of the fragments themselves. |
| `parameters` | Up to 32 fully qualified keys mapped to JSON booleans, unsigned integers or strings. The owning fragment must be selected. |
| `operation` | Required with steps. Use a paired operation from `catalog transactions` for transaction matching. |
| `window_ms` | Positive duration in milliseconds, default 5000. Bounds timing and chain budgets. |
| `steps` | Up to 128 ordered objects: `step` is a name, `args` is an array of positional atom names, `options` maps keyword names to unsigned integers or an `overflow` policy name. Omit empty arguments or options. |

Use [catalog constraints](#catalog-surface) for `sequence`, `transaction`,
`branch`, `timing` and their dependent steps: `key`, `reply`, `follow`,
`assert`, `when`, `optional`, `repeat`, `partition`, `bind`, `compare`.
For example, `{"step":"sequence","args":["socket","send","receive"]}`
requires one emitter per named phase in a single module. Omitting a
transaction's `key` uses its default fields; an explicit empty key is invalid.

**Read the decision, not just the exit status.** A well-formed report
exits 0 even with findings. Require `surface_id: "gewyc.preflight"`,
`schema_hint.schema_version: 1` and `payload.valid: true`. The payload also
includes the catalog build fields, `effective_key` (names only or null),
`finding_count` and `findings`. Each finding has a `code`, JSON pointer
`path` (zero-based indices, possibly a missing field), `message`,
`suggestion` and optional `details`. Examples:

| Code | How to repair |
| --- | --- |
| `invalid_predicate`, `unknown_signal` | Look up the family or type and use a supported spelling. |
| `missing_fact` | Select **one** of `details.producers` for `details.fact`; check its own dependencies. |
| `missing_samples` | Extend the selected producer's parameter from `details.parameters` using `suggested_offsets`. |
| `transaction_key` | Add `details.missing` and remove `details.unsupported`. |
| `transaction_phases` | Add `details.missing_predicates` or fix stage emission, module and phase collisions. |
| `step_constraint`, `completion_constraint` | Fix step order or arguments, then check `details.missing_phases` when present. |

Preflight checks **every** proposed observation, including its event and
narrative requirements. Independent issues can appear together; an invalid
step can block later checks. Recheck after repairs. Input/usage failures
(exit 2) do not replace an existing report; output failures exit 1.
Passing does not check source syntax, includes, package context or runtime
traffic. Always validate the final source with `gewyc findings` and `envelope`.

### Review a Repair

Add `--patch` to a JSON preflight to request `payload.repair`. This is a
proposal only. The compiler does not edit the input. `--out` writes the
**report**, not a repaired draft, and must be a different file. Without
`--patch`, the report has no `repair` field.

```sh
./target/lean/gewyc preflight - --json --patch <<'JSON'
{"observations":[{"pred":"process_bound"}]}
JSON
```

The original draft lacks a producer for `sock_lineage`. Its `payload.valid`
is **false**. The proposed change passes a second preflight in memory, so
`payload.repair` is:

```json
{
  "status": "complete",
  "patch": [
    {"op": "test", "path": "", "value": {"observations": [{"pred": "process_bound"}]}},
    {"op": "add", "path": "/fragments", "value": []},
    {"op": "add", "path": "/fragments/-", "value": "sock_lineage_fragment"}
  ],
  "remaining": []
}
```

| `repair.status` | Meaning |
| --- | --- |
| `not_needed` | The original draft passed. The patch is empty. |
| `complete` | The proposed edits passed preflight. The original is still invalid. |
| `partial` | The edits remove some findings. Review `remaining`, zero-based indices into the **original** `payload.findings`. |
| `manual` | No verified improvement to propose. The patch is empty and all finding indices remain. |

Review the whole JSON Patch before applying it to a copy. A nonempty
patch begins with a root `test` containing the **entire input object**:
handle the report like the draft, not like a redacted diagnostic. Never
strip the test. On any failed operation discard the copy and request a
fresh preflight. After applying the ordered `add` and `replace` operations,
preflight the actual saved draft again, even for `complete`.

The planner can supply a unique fact producer, extend a selected
fragment's valid samples, repair an explicit transaction key while
retaining allowed optional fields, disable transaction deduplication or
select the only supported retry policy. It does not choose between
producers, invent phases or relax timing limits. A candidate that exceeds
the input bounds, exposes new findings or does not reduce the original
findings is withheld. The original `valid`, `findings` and `effective_key`
never describe the candidate.

## Generate Surface

`gewyc generate <draft.json|-> [--template ID] [--json] [--out PATH]`
accepts the same [draft and limits](#preflight-surface), not a preflight
report. It runs preflight itself, without applying repairs. On success
the default output is a standalone UTF-8 `.gewy` program with one final LF.

```sh
./target/lean/gewyc generate docs/examples/coap-get.preflight.json --out target/coap-get.generated.gewy
./target/lean/gewyc findings target/coap-get.generated.gewy --json
./target/lean/gewyc envelope target/coap-get.generated.gewy --json
```

The template defaults to the operation with a single `_path` suffix, or
`draft_path` if the operation is absent or the result is not a valid ID.
Use `--template demo` to override it. IDs are bare ASCII lower snake case,
start with a letter and are at most 128 bytes. Arrays keep their order;
parameter and keyword maps print in sorted order. A single decimal sample
offset such as `"0013"` becomes the integer `13`.

With `--json`, the output is a **report**, not a source file. Require
`surface_id: "gewyc.generate"`, `schema_hint.schema_version: 1` and
`payload.roundtrip.binding_equal: true`. Read `payload.template_id` and
the decoded string `payload.source`. Treat it as private if the draft is
private. The compiler compares the entire recompiled binding to the draft
binding, including rule bodies. For a saved file, compare
`payload.roundtrip.binding_fingerprint` with
`envelope`'s `payload.surfaces.binding.fingerprint`. This fingerprint covers
the public Binding IR projection, not every rule body or the source bytes.

Invalid input, a failed preflight, a compiler rejection (for example, a
literal `$name` inside a narrative) or a changed binding exits 2 with a
diagnostic on stderr and no source or JSON report. An existing output is
left intact. Use `preflight --json` for all draft findings. Output write
failures exit 1. The generator does not attach probes, run the program or
verify its behavior in a package or against traffic.

## Frontend Surface

Command examples:

```bash
cargo run -p gewyc -- frontend dsl/udp_process_debug.gewy --json
cargo run -p gewyc -- frontend dsl/udp_process_debug.gewy --json --focus functions
```

Full fixture:

- [docs/fixtures/gewyc_frontend_udp_process_debug.json](docs/fixtures/gewyc_frontend_udp_process_debug.json)

Top-level shape:

```json
{
  "surface_id": "gewyc.frontend",
  "schema_hint": {
    "family": "gewyc",
    "surface": "frontend",
    "schema_version": 1
  },
  "payload": {
    "language_contract": {
      "language": "gewylang",
      "syntax_version": 1,
      "stage": "expanded_ast",
      "stage_version": 1
    },
    "summary": {
      "kind": "pipeline",
      "module_doc": null,
      "template_doc": null,
      "function_count": 1,
      "merged_step_count": 8,
      "focus": null
    },
    "focused_report": null,
    "report": {
      "kind": "pipeline",
      "status": { "present": true },
      "authoring": {
        "module_doc": null,
        "template_doc": null,
        "documented_functions": []
      },
      "counts": {
        "functions": 1,
        "merged_steps": 8,
        "includes": 0,
        "use_edges": 1,
        "graph_nodes": 2,
        "graph_edges": 1,
        "expansion_previews": 1
      }
    }
  }
}
```

Grouped fields to prefer:

- `payload.report.status.present`
- `payload.report.authoring`
- `payload.report.counts`

## Binding Surface

Command example:

```bash
cargo run -p gewyc -- binding dsl/udp_process_debug.gewy --json
```

The payload carries `language_contract.stage = "binding_ir"`.

`payload.fingerprint` identifies the complete ordered public Binding IR
projection. Its
`algorithm`, `encoding_version`, and `digest` fields are owned by
`gewylang-ir`, not by the outer `gewyc` envelope.

Grouped fields to prefer:

- `payload.fingerprint`
- `payload.status.has_window`
- `payload.status.has_reason_profile`
- `payload.status.has_program_model`
- `payload.counts.fragments`
- `payload.counts.fragment_params`
- `payload.counts.evidence_overrides`

Legacy fields still present:

- `payload.template_id`
- `payload.fragments`
- `payload.window`
- `payload.reason_profile`
- `payload.program_model`
- `payload.fragment_params`
- `payload.evidence_overrides`

Use the grouped fields when you only need posture.
Use the legacy fields when you need exact binding detail.

## Diagnostics Surface

Command example:

```bash
cargo run -p gewyc -- diagnostics dsl/udp_process_debug.gewy --json
```

Grouped fields to prefer:

- `payload.status.has_program_model`
- `payload.status.has_reason_model`
- `payload.counts.fragments`
- `payload.counts.program_rules`
- `payload.counts.reason_rules`

Legacy fields still present:

- `payload.template_id`
- `payload.fragments`
- `payload.program_model`
- `payload.reason_model`

Each model still carries exact per-rule diagnostics under `rules[]`.

## Findings Surface

Command example:

```bash
cargo run -p gewyc -- findings dsl/udp_process_debug.gewy --json
```

Representative parse-failure fixture:

- [docs/fixtures/gewyc_findings_parse_failure.json](docs/fixtures/gewyc_findings_parse_failure.json)

Current shape:

```json
{
  "surface_id": "gewyc.findings",
  "schema_hint": {
    "family": "gewyc",
    "surface": "findings",
    "schema_version": 1
  },
  "payload": {
    "summary": {
      "finding_count": 0,
      "next_step": "findings are clear; continue with `gewyc explain` or runtime verification"
    },
    "findings": []
  }
}
```

Prefer these grouped fields first:

- `payload.summary.finding_count`
- `payload.summary.next_step`

Treat `payload.findings[]` as the stable detailed contract.

## Stages Surface

Command example:

```bash
cargo run -p gewyc -- stages dsl/udp_process_debug.gewy --json
```

Full fixture:

- [docs/fixtures/gewyc_stages_udp_process_debug.json](docs/fixtures/gewyc_stages_udp_process_debug.json)

Grouped fields to prefer:

- `payload.summary.finding_count`
- `payload.summary.next_step`
- `payload.status.parse_ok`
- `payload.status.validation_ok`
- `payload.status.diagnostics_ok`
- `payload.counts.validation_fragments`
- `payload.counts.validation_program_rules`
- `payload.counts.validation_reason_rules`
- `payload.counts.sampled_payload_offsets`
- `payload.counts.required_payload_offsets`
- `payload.counts.unsupported_payload_offsets`

Detailed phase sections remain:

- `payload.parse`
- `payload.validation`
- `payload.diagnostics`

For a parsed source, `payload.validation.checks` includes `ir_invariants`.
This records that the product-independent Binding/Diagnostics/Analysis
coherence gate ran before any IR projection was published.

This surface is the best machine-readable phase spine below `explain`.

## Envelope Surface

Command example:

```bash
cargo run -p gewyc -- envelope dsl/udp_process_debug.gewy --json
```

Representative success fixture:

- [docs/fixtures/gewyc_envelope_udp_process_debug.json](docs/fixtures/gewyc_envelope_udp_process_debug.json)

Grouped fields to prefer:

- `payload.summary.finding_count`
- `payload.summary.next_step`
- `payload.status.has_binding`
- `payload.status.has_diagnostics`
- `payload.status.finding_count`
- `payload.surfaces.binding`
- `payload.surfaces.diagnostics`
- `payload.surfaces.findings`
- `payload.surfaces.stages`

Compatibility fields remain at top level:

- `payload.binding`
- `payload.diagnostics`
- `payload.findings`
- `payload.stages`

The `surfaces` object is the preferred grouped entry point for new consumers.

When you only need one compact route before opening nested surfaces, read:

1. `payload.summary.finding_count`
2. `payload.summary.next_step`
3. `payload.surfaces.stages`
4. `payload.surfaces.findings`

## IR Surface

Command example:

```bash
cargo run -p gewyc -- ir dsl/udp_process_debug.gewy --json
cargo run -p gewyc -- dsl/udp_process_debug.gewy --emit ir --json
```

This direct surface carries `language_contract.stage = "analysis_ir"`.
`gewyc explain --focus ir` embeds the same analysis stage with additional
lowering-delta and troubleshooting context.

Full fixture:

- [docs/fixtures/gewyc_ir_udp_process_debug.json](docs/fixtures/gewyc_ir_udp_process_debug.json)

Grouped fields to prefer:

- `payload.fingerprint`
- `payload.status.has_program_model`
- `payload.status.has_reason_model`
- `payload.status.has_model_compare`
- `payload.counts.program_rules`
- `payload.counts.reason_rules`
- `payload.analysis.model_compare`
- `payload.analysis.history_snapshot`

Legacy fields remain:

- `payload.template_id`
- `payload.program_model`
- `payload.reason_model`
- `payload.model_compare`
- `payload.history_snapshot`

Each complete model also has a `fingerprint`. Both embedded history snapshots
use `source_ir_fingerprint`, which identifies the complete Analysis IR rather
than only the compact history fields. Fingerprints are deterministic cache and
comparison identities; they are not authenticity signatures.

To compare rule match conditions that the v1 predicate summaries omit, use
`gewyc ir <path.gewy> --predicates --json`. This opt-in surface is
`gewyc.ir.predicates`. Read `payload.predicates` for the ordered typed
operands and `payload.predicate_fingerprint` for their separately versioned
digest. See the [predicate encoding and comparison scope](book/reference-ir-lowering.md#comparing-predicate-operands).
Add `--against baseline.gewy` to obtain the separate `gewyc.ir.predicates.diff`
surface: two predicate fingerprints and a bounded list of changed operand paths.

## Explain Surface

Command examples:

```bash
cargo run -p gewyc -- explain dsl/udp_process_debug.gewy --json
cargo run -p gewyc -- explain dsl/udp_process_debug.gewy --json --focus frontend
```

Focused validation fixture:

- [docs/fixtures/gewyc_explain_validation_udp_process_debug.json](docs/fixtures/gewyc_explain_validation_udp_process_debug.json)

The explain surface is the umbrella machine-facing troubleshooting view.

Top-level shape:

```json
{
  "surface_id": "gewyc.explain",
  "schema_hint": {
    "family": "gewyc",
    "surface": "explain",
    "schema_version": 1
  },
  "payload": {
    "ok": true,
    "summary": { "...": "..." },
    "focused_report": null,
    "frontend": { "...": "..." },
    "binding": { "...": "..." },
    "validation": { "...": "..." },
    "diagnostics": { "...": "..." },
    "findings": { "...": "..." }
  }
}
```

Prefer these grouped fields in `payload.summary`:

- `stage_status`
- `analysis`
- `shape_notes`
- `excerpts`

Compatibility fields remain in parallel:

- `parse_ok`
- `validation_ok`
- `diagnostics_ok`
- `authoring_context`
- `lowered_binding_summary`
- `frontend_lowering_delta`
- `binding_shape_note`
- `validation_shape_note`
- `diagnostics_shape_note`
- `parse_source_excerpt`
- `validation_excerpt`
- `diagnostics_excerpt`

### Explain `focused_report`

Focused JSON now tries to use one shared shell:

- `kind`
- `status`
- `analysis`
- `shape_notes`
- `excerpts`
- `report`

Not every focus uses every group, but new consumers should expect this shell.

Examples:

- parse focus:
  - `status.ok`
  - `analysis.finding`
  - `excerpts.parse_source`
- frontend focus:
  - `status.present`
  - `analysis.authoring_context`
  - `report`
- binding focus:
  - `status.present`
  - `analysis.lowered_binding_summary`
  - `analysis.frontend_lowering_delta`
  - `shape_notes.binding`
- ir focus:
  - `status.present`
  - `analysis.ir_lowering_delta`
  - `shape_notes.ir`
- validation focus:
  - `status.ok`
  - `shape_notes.validation`
  - `excerpts.validation`
- diagnostics focus:
  - `status.ok`
  - `status.present`
  - `shape_notes.diagnostics`
  - `excerpts.diagnostics`

## Consumption Patterns

This section is for practical consumers that want a stable first read without
relearning every surface.

### `jq`: gate on `explain.payload.summary.stage_status`

Use this when you want one command that decides whether the source is healthy
enough to continue.

```bash
cargo run -p gewyc -- explain dsl/udp_process_debug.gewy --json \
  | jq '.payload.summary.stage_status'
```

Typical read pattern:

1. if `parse == false`, stop and inspect parse-focused output
2. if `validation == false`, inspect validation-focused output
3. if `diagnostics == false`, inspect diagnostics-focused output
4. otherwise continue into binding, IR, or runtime validation

### `jq`: read the envelope summary first

Use this when you want one compact machine-facing posture answer before opening
nested surfaces.

```bash
cargo run -p gewyc -- envelope dsl/udp_process_debug.gewy --json \
  | jq '.payload.summary'
```

Preferred read:

- `payload.summary.finding_count`
- `payload.summary.next_step`
- `payload.status`

### `jq`: pull the first parse excerpt

Use this when an editor or pre-commit hook wants a source-local marker.

```bash
cargo run -p gewyc -- explain dsl/udp_process_debug.gewy --json --focus parse \
  | jq '.payload.focused_report.excerpts.parse_source'
```

Preferred read:

- `payload.focused_report.status.ok`
- `payload.focused_report.analysis.finding`
- `payload.focused_report.excerpts.parse_source`

Failure fixture:

- [docs/fixtures/gewyc_explain_parse_failure.json](docs/fixtures/gewyc_explain_parse_failure.json)

### `jq`: pull the first validation coverage issue

Use this when a tool wants payload-offset posture instead of general findings.

```bash
cargo run -p gewyc -- explain dsl/udp_process_debug.gewy --json --focus validation \
  | jq '.payload.focused_report.excerpts.validation'
```

Preferred read:

- `payload.focused_report.status.ok`
- `payload.focused_report.shape_notes.validation`
- `payload.focused_report.excerpts.validation`

Failure fixture:

- [docs/fixtures/gewyc_explain_validation_failure.json](docs/fixtures/gewyc_explain_validation_failure.json)

### `jq`: pull frontend authoring context

Use this when a review tool wants the documentation posture without reading the
entire frontend graph.

```bash
cargo run -p gewyc -- frontend dsl/udp_process_debug.gewy --json \
  | jq '.payload.report.authoring'
```

Preferred read:

- `payload.report.status.present`
- `payload.report.authoring.module_doc`
- `payload.report.authoring.template_doc`
- `payload.report.authoring.documented_functions`

### Editor / diagnostics adapter

For a lightweight editor integration, the practical sequence is:

1. run `gewyc explain <path> --json`
2. read `payload.summary.stage_status`
3. if parse failed, rerun with `--focus parse`
4. if validation failed, rerun with `--focus validation`
5. if diagnostics failed, rerun with `--focus diagnostics`
6. only show `report` detail panes after the stage gate is green

### Lese / panel consumer

For a panel-oriented consumer such as `leserpent`, a good default mapping is:

- top strip:
  - `explain.payload.summary.stage_status`
  - `explain.payload.summary.next_step`
- authoring card:
  - `explain.payload.summary.analysis.authoring_context`
- lowering card:
  - `explain.payload.summary.analysis.lowered_binding_summary`
  - `explain.payload.summary.analysis.frontend_lowering_delta`
- diagnostics card:
  - `explain.payload.summary.shape_notes`
  - `explain.payload.summary.excerpts`
- drilldown tabs:
  - `explain.payload.frontend`
  - `explain.payload.binding`
  - `explain.payload.validation`
  - `explain.payload.diagnostics`
  - `explain.payload.focused_report`

### Migration rule for existing consumers

If a consumer already reads older flat fields, migrate in this order:

1. switch routing logic to grouped fields
2. keep legacy field reads for fallback rendering
3. stop branching on ad hoc sibling fields
4. treat missing grouped objects as an older-surface compatibility path

This lets consumers become more robust without requiring an all-at-once
rewrite.

## Evolution Rules

If you are adding to a `gewyc` JSON surface, prefer this order:

1. add to a grouped object first
2. keep older flat fields if they are already shipped
3. update tests that lock the grouped contract
4. update this page in the same patch

Do not widen the surface by adding ad hoc sibling fields when one of the
existing groups already matches the meaning.

## Implementation Anchors

These files are the current implementation anchors for the JSON surfaces:

- [src/gewyc/frontend_focus/json.rs](src/gewyc/frontend_focus/json.rs)
- [src/gewyc/render/surfaces.rs](src/gewyc/render/surfaces.rs)
- [src/gewyc/explain/render.rs](src/gewyc/explain/render.rs)
- [src/gewyc/explain_support/focus.rs](src/gewyc/explain_support/focus.rs)
- [src/gewyc/ir_focus/render.rs](src/gewyc/ir_focus/render.rs)

These tests currently lock the grouped contract direction:

- [src/gewyc/tests/frontend_surface.rs](src/gewyc/tests/frontend_surface.rs)
- [src/gewyc/tests/explain_surface.rs](src/gewyc/tests/explain_surface.rs)
- [src/gewyc/tests/integration.rs](src/gewyc/tests/integration.rs)
- [src/gewyc/tests/ir.rs](src/gewyc/tests/ir.rs)

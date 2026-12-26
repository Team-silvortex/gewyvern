# Machine Contract

This note defines the narrow machine-facing contract that downstream tooling
should rely on when integrating with `gewyvern`.

It exists to separate:

- the stable diagnosis spine that automation should depend on
- the wider report/presentation payloads that may still evolve

For the broader release posture, see
[docs/v0.14-posture.md](v0.14-posture.md).

For the operator-facing surface overview, see
[docs/surface-stability.md](surface-stability.md).

For the shared tightening ritual across compiler, runtime-config, certificate,
and export surfaces, see
[docs/machine-surface-freeze.md](machine-surface-freeze.md).

If you want the nearby companion shelves around this page, use:

- [Saved DNS evidence](dns-evidence.md)
  Separate read-only `dns_evidence` v1 report and exit codes. It does not
  change the export schema or the stable diagnosis fields.
- [Saved HTTP/1.1 evidence](http-evidence.md)
  Separate `http_evidence` v1 report for prefixes, sequences and timed
  transactions. Recomputes retained metrics and checks selected saved
  totals. The capture schema and live diagnosis fields do not change.
- [Saved HTTP/2 evidence](http2-evidence.md)
  Separate `http2_evidence` v1 report for socket-local stream observations,
  resets and grants. Only an independent `http2_exchange_trace` supplies the
  ordered request and response markers used for association, concurrency
  and modeled balances. The four capture formats are unchanged.
- [Saved gRPC evidence](grpc-evidence.md)
  Separate `grpc_evidence` v1 report. Only `grpc_exchange_trace` supplies
  verified request markers, message lengths and explicit status codes.
  The nested HTTP/2 report retains the request indexes; HTTP-only input
  never produces an RPC summary. No capture or runtime schema change.
- [Saved OTLP evidence](otlp-evidence.md)
  Separate `otlp_evidence` v1 report. An `otlp_exchange_trace` links
  independent markers to HTTP transactions or HTTP/2 and gRPC events.
  Success, warnings, partial or total rejection and failed calls remain
  distinct. Item counts are decimal strings or null. Bare transport reports
  never produce export totals.
- [Saved Redis RESP2 evidence](redis-evidence.md)
  Separate `redis_evidence` v1 report for ordered frame metadata, error
  locations and measured serial command timings. Batched replies alone
  never establish request associations.
- [Saved PostgreSQL evidence](postgres-evidence.md)
  Separate `postgres_evidence` v1 report. Both sources link observed Ready
  states and errors. Only a `postgres_v3_exchange_trace` supplies the
  ordered frontend tags needed for Sync and operation associations.
- [Saved MySQL evidence](mysql-evidence.md)
  Separate `mysql_evidence` v1 report. A saved backend report establishes
  reply order only. A `mysql_classic_exchange_trace` can link preparation,
  execution, result parts and status samples. An ERR is not a status sample.
- [Saved Memcached evidence](memcached-evidence.md)
  Separate `memcached_evidence` v1 report. Only an independent
  `memcached_binary_exchange_trace` can pair responses with requests.
  A quiet request without an observed reply is neither a hit, a miss nor
  a confirmed mutation. The reply-only capture schema does not change.
- [Saved MQTT evidence](mqtt-evidence.md)
  Separate `mqtt_evidence` v1 report. Broker frames establish flags and
  per-socket events only. Only an independent `mqtt311_exchange_trace`
  can associate QoS confirmations and retransmissions across sessions
  continued by the broker. Protocol completion does not prove delivery.
- [Saved Kafka Produce evidence](kafka-evidence.md)
  Separate `kafka_evidence` v1 report. Only an independent
  `kafka_produce_exchange_trace` supplies socket-local correlation IDs
  and per-partition results. `exchange_summary.requests` preserves attempts;
  `batches` follows explicit retry links. No reply for `acks=0` is expected,
  not proof of delivery. Broker errors do not measure lost records.
- [Saved AMQP 0-9-1 evidence](amqp-evidence.md)
  Separate `amqp_evidence` v1 report. An independent `amqp091_exchange_trace`
  separates broker confirms from client dispositions in each channel
  lifetime. Event `request_indexes` can link a range of outstanding requests.
  Tags are exact decimal strings in output. Redelivery links require
  explicit evidence; a requeue request or redelivered bit alone is not a link.
- [Saved Core NATS evidence](nats-evidence.md)
  `nats_evidence` v1 reads `nats_core_messages` for MSG/HMSG byte counts only.
  Only an independent `nats_core_exchange_trace` has `exchange_summary`.
  Subscription, publication and request indexes are report-wide. Separate
  a response publication from the first linked delivery to its requester;
  extra matching SIDs do not create extra replies.
- [Saved SMTP evidence](smtp-evidence.md)
  `smtp_evidence` v1 checks saved `smtp_data_turns`. Only independent
  `smtp_exchange_trace` rows produce `exchange_summary.transactions`.
  Use connection-local event indexes, report-wide transaction indexes and
  per-transaction recipient positions. Mixed envelope decisions and slots
  included in a submission are separate counts. Never equate 354 with a
  final result, or a post-dot acceptance with mailbox delivery.
- [docs/book/reference-diagnosis-spine.md](book/reference-diagnosis-spine.md)
  Exact lookup for the diagnosis fields most consumers read first.
- [docs/service-behavior.md](service-behavior.md)
  Durable runtime-service note for `--serve`, API refresh, and degraded mode.
- [docs/security-posture.md](security-posture.md)
  Practical trust and exposure boundary for using these machine-facing routes.

## Scope

This contract is intentionally narrow.

It is the recommended machine-facing surface for:

- automation
- rerank/enrich pipelines
- external-engine integration
- sidecar and orchestration adapters

It is not a promise that every JSON field produced by `gewyvern` is equally
stable.

## Runtime Evidence Loss Accounting

Runtime facts that do not participate in reconstruction must remain visible in
`rejected_facts`, `rejected_fact_summary`, and `debug_summary.rejected_facts`.
The stable rejection reasons are documented in
[docs/export-format.md](export-format.md). In particular:

- `before_window_start` identifies evidence older than the active window
- `after_lateness_cutoff` identifies evidence newer than the configured
  lateness allowance

These facts must not contribute to reconstructed flows, and their presence
marks `debug_summary.degraded` as true. Reason values may grow additively in a
minor contract version, but decoders reject unknown values rather than silently
reclassifying evidence loss.

## Compiler Surface Wrapper

For compiler-oriented `gewyc ... --json` consumers, the top-level wrapper is
now part of the intended machine contract candidate:

- `surface_id`
- `schema_hint`
- `contract_hint`
- `payload`

Use it this way:

- route by `surface_id`
- gate parser behavior with `schema_hint.schema_version`
- prefer grouped reads under `payload` when
  `contract_hint.compatibility == "grouped_payload_preferred"`
- treat flat fields inside `payload` as compatibility carry-over when
  `contract_hint.legacy_fields == "retained_in_payload"`

## Preferred Inputs By Use Case

### Release Automation

Prefer:

- `cargo run --quiet --bin gewyvern_validate -- --json release-gate`
- `cargo run --quiet --bin gewyvern_validate -- --json remote-linux-host-validation`

Use `release-gate` as the stable machine-facing ship/no-ship wrapper for the
current default release path. Use `remote-linux-host-validation` when the
caller needs one structured Linux-host proof object instead of only the
top-level gate result.

Treat
`sudo cargo run --quiet --bin gewyvern_validate -- --json juice-shop-container-validation`
as a separate high-signal evidence shelf, not as a default release-gate stage.
It is intentionally a stronger Linux/BPF target-lab proof that may require
Docker plus attach privileges and should therefore be consumed explicitly rather
than assumed by generic CI.

### Operator Automation

Prefer:

- `--summary-only --json`

This is the best entrypoint when the consumer wants one rendered conclusion per
target and does not need the full flow arrays.

### ML / Enrichment / External Engines

Prefer:

- `/v1/latest/analysis.json`
- `/v1/latest/targets/<path-segment>/analysis.json`

This is the best entrypoint when the consumer wants the diagnosis spine plus
the target's materialized protocol/process summaries.

### Training / Replay / Dataset Export

Prefer:

- `/v1/latest/training-example.json`
- `/v1/latest/targets/<path-segment>/training-example.json`
- `/v1/latest/training-dataset.json`
- `/v1/latest/targets/<path-segment>/training-dataset.json`

This is the best entrypoint when the consumer wants a stable, model-oriented
sample that already separates:

- input features
- supervision / built-in guidance targets
- provenance / ingest posture

Use the dataset manifest routes when the consumer wants to enumerate those
samples in batch and discover the declared supervision heads without copying the
sample payload itself.

### Scan Enumeration

Prefer:

- `/v1/latest/targets`

Use `target_refs[].path_segment` as the canonical routing token for target-level
requests. Do not invent target URLs from display names.

### Rich Rendered Reports

`report.json` and scan-level report JSON are still useful, but they should be
treated as richer rendered report surfaces rather than the primary machine
contract.

Use them when you want:

- a broader rendered payload for operator tooling
- scan-level rollups and presentation-oriented context
- a convenient all-in-one report surface

Do not prefer them over `summary.json` or `analysis.json` for long-lived
automation contracts.

## Stable Core: Training Example JSON

For:

- `/v1/latest/training-example.json`
- `/v1/latest/targets/<path-segment>/training-example.json`

downstream tools should treat the following top-level fields as the stable core:

- `kind`
- `schema_version`
- `name`
- `sample_id`
- `template_id`
- `input`
- `supervision`
- `provenance`

Current stable `input` subshape:

- `target_status`
- `primary_module_kind`
- `primary_failure_stage`
- `primary_failure_mode`
- `primary_failure_detail`
- `primary_failure_confidence`
- `primary_failure_basis`
- `ambiguous`
- `competing_hypotheses`
- `suspect_modules`
- `protocol_flows`
- `process_network_profiles`
- `augmentations`
- `external_sidecar_context`
- `has_external_capability_profile`
- `external_capability_status`
- `external_hint_status`
- `external_context_status`
- `external_sidecar_trust_level`
- `external_sidecar_consumption_mode`

Current stable `supervision` subshape:

- `operator_guidance_status`
- `operator_guidance_action`
- `operator_guidance_reason`
- `operator_guidance_summary`
- `targets`

Current stable `supervision.targets` subshape:

- `diagnosis`
- `guidance`
- `automation`
- `ranking`

Current stable `provenance` subshape:

- `ingest_mode`
- `ingest_mode_note`
- `ingest_trust_mode`
- `pid_attribution_status`
- `fragments_loaded`
- `flows`
- `program_findings`
- `module_findings`

## Stable Core: Training Dataset Manifest JSON

For:

- `/v1/latest/training-dataset.json`
- `/v1/latest/targets/<path-segment>/training-dataset.json`

downstream tools should treat the following top-level fields as the stable core:

- `kind`
- `schema_version`
- `snapshot_kind`
- `target_count`
- `sample_format`
- `sample_schema_version`
- `split_policies`
- `supervision_heads`
- `samples`

Current stable `samples[]` subshape:

- `name`
- `sample_id`
- `path_segment`
- `group_key`
- `split_hints`
- `sample_path`
- `dataset_path`

## Stable Core: Summary JSON

For `--summary-only --json`, downstream tools should treat the following fields
as the stable core:

- `kind`
- `name`
- `primary_module_kind`
- `primary_failure_stage`
- `primary_failure_mode`
- `primary_failure_detail`
- `primary_failure_confidence`
- `primary_failure_basis`
- `operator_guidance_status`
- `operator_guidance_action`
- `operator_guidance_reason`
- `operator_guidance_summary`
- `ambiguous`
- `competing_hypotheses`
- `ingest_mode`
- `ingest_mode_note`
- `ingest_trust_mode`
- `pid_attribution_status`
- `pid_attribution_note`
- `augmentations`

## Stable Core: Validation Harness JSON

For `gewyvern_validate ... --json`, downstream tools should treat the
top-level wrapper as the stable core:

- `schema_version`
- `ok`
- `command`
- `name`
- `checks`
- `evidence_dir`
- `extra`

Current version gate:

- `schema_version = 1`

Practical reading rule:

- gate the parser with `schema_version`
- route follow-up logic by `command`
- treat `checks` as the compact stage/evidence ledger
- use `evidence_dir` as the on-disk root for deeper inspection
- read `extra` only through the documented per-command keys below

### Validation Transport Safety

Native validation clients and `gewyvern_socket_send` share the root
`transport_safety` TCP connector. Address-resolution time consumes one
connection deadline and at most eight resolved candidates are attempted.
Callers retain their own read/write timeout policy; the validation HTTP layer
additionally owns request-component validation, the 1 MiB response limit,
strict success/header parsing, and chunked-body decoding.

`gewyvern_socket_send --raw-line` accepts exactly one non-empty CR/LF-free
UTF-8 line. Its payload plus the appended newline must fit the socket-ingest
64 KiB line limit shared from `socket_input`; oversized or multiline input is
rejected before any connection is attempted.

The sender also requires exactly one of `--socket` or `--tcp-socket` and at
most one explicit payload mode. `--template` and `--raw-line` are mutually
exclusive in either order; no payload option means the UDP template default.

### Release Gate JSON

For `gewyvern_validate -- --json release-gate`, the stable `extra` core is:

- `stages.build_packages`
- `stages.release_container_check`
- `stages.three_module_stack_smoke`
- `stages.debugger_cross_validation`
- `stages.pathological_container_validation`
- `stages.remote_linux_host_validation`
- `remote`
- `gate_posture`
- `ship_signal`
- `next_step`

Current interpretation:

- `remote = null`
  - the current run did not execute the remote Linux stage
- `remote != null`
  - the current run executed the remote Linux stage and exposed a structured
    Linux proof summary for that run
- `gate_posture`
  - the shortest overall release-gate reading
- `ship_signal`
  - the caller-facing release decision signal
- `next_step`
  - the shortest follow-up instruction for the current gate posture

The practical Linux target-lab shelf is intentionally not part of
`release-gate.extra.stages.*` today. Consumers that want that stronger Linux
evidence should call `juice-shop-container-validation`,
`ftp-denied-container-validation`, or
`ldap-bind-denied-container-validation` explicitly and merge the result as an
additional release artifact instead of assuming every release-gate run
performed it.

When a caller wants one directory-level release artifact map instead of only
the in-band JSON object, `release-gate` also refreshes these companion files
under `evidence_dir`:

- `release-gate-artifacts.json`
- `release-gate-artifacts.txt`

Use them as the compact shelf index for which release-facing evidence
directories and summary files are currently present, including optional
high-signal artifacts such as `juice-shop-container`.

Artifact-index schema v2 binds the JSON index and text summary with one bounded
`publication_id`. Both files are staged through synced same-directory temporary
files; the summary lands first and JSON is the machine commit point. Consumers
must reject a missing, duplicated, malformed, or mismatched publication ID
instead of combining files from concurrent or interrupted release-gate runs.

Each indexed artifact also records `stage_ran` as `true`, `false`, or `null`.
`true` means the current gate completed that producer stage and therefore must
publish a `present` artifact; `false` is reported as `not_run` even if stale
files exist; `null` denotes an independently collected optional shelf. A
completed stage with an `absent` artifact publishes an `incomplete` index for
diagnostics and then fails the release gate. In particular, the three-module
stack writes its compact summary to
`target/validation/resilience-summary.txt`, never to an ephemeral work tree.

### Summary Contract Semantics

- `primary_failure_*`
  - the main conservative diagnosis spine
- `operator_guidance_*`
  - the built-in next-step guidance surface for standalone `gewyvern`
- `ambiguous`
  - whether the current target should be treated as multi-hypothesis
- `competing_hypotheses`
  - the concrete competing explanation hints behind that ambiguity
- `augmentations`
  - additive built-in or external annotations; these do not replace the
    diagnosis spine

## Stable Core: Analysis Snapshot JSON

For:

- `/v1/latest/analysis.json`
- `/v1/latest/targets/<path-segment>/analysis.json`

downstream tools should treat the following fields as the stable core:

- `target_status`
- `primary_process_profile`
- `primary_module_kind`
- `primary_module_family`
- `primary_failure_stage`
- `primary_failure_mode`
- `primary_failure_detail`
- `primary_failure_confidence`
- `primary_failure_basis`
- `evidence_posture`
- `automation_outcome`
- `operator_guidance_status`
- `operator_guidance_action`
- `operator_guidance_reason`
- `operator_guidance_summary`
- `ambiguous`
- `competing_hypotheses`
- `operations`
- `phases`
- `missing_transitions`
- `suspect_areas`
- `suspect_modules`
- `augmentations`
- `external_sidecar_context`
- `has_external_capability_profile`
- `external_capability_status`
- `external_hint_status`
- `external_context_status`
- `external_sidecar_trust_level`
- `external_sidecar_consumption_mode`
- `process_network_profiles`
- `protocol_flows`

### Analysis Contract Semantics

- `target_status`
  - top-level rendered state such as healthy, attention, or idle
- `primary_process_profile`
  - the current best process-level rollup when one exists
- `primary_module_family`
  - stable family-level band so orchestration can route request-response,
    auth, database, and similar classes without reinterpreting module ids
- `process_network_profiles`
  - process-level grouped diagnosis summaries
- `protocol_flows`
  - the target's protocol-path summaries
- `operations`
  - top-level rolled-up operation names so consumers can classify the path family
    without first choosing a nested profile
- `phases`
  - top-level rolled-up observed phases so consumers can reason about progress
    without mining protocol flows directly
- `missing_transitions`
  - top-level rolled-up transition gaps so consumers do not have to mine nested
    profile/flow data first
- `suspect_areas`
  - top-level rolled-up operational pressure areas such as transport or
    authentication
- `suspect_modules`
  - additive module-level suspicion hints, not the primary contract on their
    own
- `external_sidecar_context`
  - the additive machine-facing summary of richer sidecar collaboration output
    when an external diagnosis partner publishes higher-level context
- `external_sidecar_trust_level`
  - a stable orchestration-friendly band for whether the sidecar contract can
    be trusted directly, should be treated as degraded, or remains unverified
- `external_context_status`
  - whether the richer sidecar context surface itself was declared by the
    capability handshake or had to be downgraded conservatively
- `external_sidecar_consumption_mode`
  - a stable consumption hint for the strongest nearby sidecar posture currently
    exposed on this target, so orchestration does not have to reinterpret raw
    merge hints on every poll
- `evidence_posture`
  - stable evidence-strength bucket that compresses ingest trust, ambiguity,
    and failure basis into one machine-facing posture
- `automation_outcome`
  - stable top-level automation bucket so consumers do not have to bind
    directly to lower-level guidance action strings

### Stable Subshape: `primary_process_profile`

When `primary_process_profile` is non-null, downstream tools should treat the
following fields as the stable subshape:

- `pid`
- `comm`
- `status`
- `ambiguous`
- `primary_module_kind`
- `primary_failure_stage`
- `primary_failure_mode`
- `primary_failure_detail`
- `primary_failure_confidence`
- `primary_failure_basis`
- `competing_hypotheses`
- `operations`
- `module_kinds`
- `phases`
- `missing_transitions`
- `suspect_areas`
- `suspect_modules`
- `healthy_flows`
- `attention_flows`

### Stable Subshape: `process_network_profiles[]`

Each item in `process_network_profiles` should be treated as carrying the same
stable subshape as `primary_process_profile`.

That means downstream automation may safely depend on process-level grouped
diagnosis summaries without separately reverse-engineering their field set.

### Stable Subshape: `protocol_flows[]`

Each item in `protocol_flows` should be treated as the stable protocol-path
summary shape:

- `program_flow`
- `process`
- `operation`
- `network_module_kind`
- `network_module_kinds`
- `status`
- `failure_mode`
- `failure_detail`
- `failure_confidence`
- `failure_basis`
- `phases`
- `last_phase`
- `missing_transitions`
- `suspect_areas`

The nested `process` object should be treated as the stable lightweight process
shape:

- `pid`
- `comm`

## Stable Core: Scan Header JSON

For scan-level report JSON, the stable header fields are:

- `kind`
- `name`
- `target_count`
- `scan_all`
- `total_targets`
- `healthy_targets`
- `attention_targets`
- `idle_targets`

Use these fields for top-level scan status and count logic.

## Stable Core: API Target Routing

The stable API target-routing surface is:

- `/v1/latest/targets`
- `target_refs[].name`
- `target_refs[].path_segment`
- `target_refs[].url_path`

The contract expectation is:

- `name`
  - human-facing target name
- `path_segment`
  - canonical machine-facing routing token
- `url_path`
  - ready-to-use route path for direct fetches

`target_refs[]` may also expose additive presence hints:

- `has_external_sidecar_context`
- `has_external_evidence_chain_enrichment`
- `has_external_diagnostic_opinion`
- `has_external_capability_profile`
- `external_capability_status`
- `external_hint_status`
- `external_context_status`
- `external_sidecar_trust_level`
- `external_sidecar_consumption_mode`

These flags do not change the routing contract. They are lightweight polling
hints that help consumers choose which targets are worth deeper sidecar-aware
fetches.

## Additive Contract: API Meta Presence Signals

For lightweight polling, `/v1/latest/meta` may also expose additive presence
signals for richer sidecar collaboration context:

- `has_external_sidecar_context`
- `has_external_evidence_chain_enrichment`
- `has_external_diagnostic_opinion`
- `has_external_capability_profile`
- `external_capability_status`
- `external_hint_status`
- `external_context_status`
- `external_sidecar_trust_level`
- `external_sidecar_consumption_mode`

These fields are intended as cheap routing hints:

- pollers can decide whether they need to fetch `analysis.json`
- consumers can distinguish "no sidecar context at all" from "sidecar context
  exists but only one collaboration surface is present"

`/v1/capabilities` also declares:

- `debug_session`
- `external_sidecar_context`
- `external_capability_profile`
- `external_context_status`
- `external_sidecar_trust_level`
- `external_sidecar_consumption_mode`

to indicate that the running API surface knows how to publish these additive
presence signals.

When `debug_session` is true, consumers can use:

- `/v1/latest/debug-session.json`
- `/v1/latest/targets/<path-segment>/debug-session.json`

These compact surfaces do not replace `analysis.json`, `debugger-console.json`,
or `protocol-reading.json`; they point at them in one ordered investigation view
with recommended focus, failure spine, operator guidance, debugger posture, and
next-step links. Treat `debugger_posture` and `debugger_route` as derived
reading shortcuts, not as replacements for the diagnosis spine.

`debugger_posture` answers "how much should I trust the current conclusion?":

- `healthy`
- `ready_to_escalate`
- `needs_evidence`
- `needs_hypothesis_review`
- `advisory`
- `needs_human_review`

`debugger_route` answers "which debugger surface should I open first?":

- `primary_step`
- `fallback_step`
- `escalation_allowed`
- `reason`

For the API debug-session surfaces, `primary_step` and `fallback_step` are
objects with:

- `kind`
- `path`

For the local CLI `--debug-session --json` surface, the same route shape uses:

- `kind`
- `command`

`next_steps` is the additive follow-up shelf. API variants carry `path` on each
step; the local CLI variant carries `command`.

## Additive Contract: Augmentations

`augmentations` are append-only.

Downstream consumers should assume:

- the diagnosis spine remains authoritative
- augmentations add hints, enrichments, recommendations, or external opinions
- built-in and external augmentations may coexist

Recommended stable subfields on each augmentation:

- `kind`
- `name`
- `summary`
- `confidence`
- `producer_stage`
- `producer_pass`
- `data`

Only the outer augmentation shape should be treated as stable by default.
Pass-specific `data` internals should be treated as looser unless separately
documented.

## Additive Contract: External Sidecar Context

When an external engine publishes richer diagnosis-partner output such as
`evidence_chain_enrichment` or `diagnostic_opinion`, `gewyvern` may surface an
additive top-level:

- `external_sidecar_context`

This field is intended to be easier for machine consumers to read than parsing
augmentation internals directly.

Current subshape:

- `evidence_chain_enrichment`
- `diagnostic_opinion`

Each subobject may be `null` or carry:

- `summary`
- `confidence`
- `producer_stage`
- `producer_pass`
- `handoff_readiness`
- `merge_hint`
- `consumption_mode`

Contract expectation:

- the core diagnosis spine remains authoritative
- sidecar context is additive only
- `handoff_readiness` and `merge_hint` should be treated as collaboration hints
  rather than replacements for built-in `operator_guidance_*`
- `consumption_mode` is the preferred stable machine-facing interpretation of
  those collaboration hints when downstream tooling wants a simpler policy layer

Current `consumption_mode` values:

- `append_only`
  - sidecar output should remain additive context only
- `guidance_context`
  - sidecar enrichment can safely be read as guidance-adjacent context
- `operator_guidance_support`
  - sidecar enrichment is reinforcing the current built-in guidance strongly
- `operator_review`
  - sidecar opinion is valuable, but still should be treated as operator-review context
- `guidance_candidate`
  - sidecar opinion is the strongest nearby guidance candidate currently exposed

## Explicitly Non-Contract Areas

Do not treat the following as stable integration anchors:

- exact HTML layout or wording
- full `report.json` payload shape outside the diagnosis spine
- incidental ordering of decorative fields
- convenience family labels such as `*_family` helper fields unless you are
  deliberately using them as display hints
- pass-specific augmentation `data` internals
- undocumented `gewyc` JSON surfaces

## Recommended Integration Pattern

For most consumers:

1. use `summary.json` when you want one conservative result per rendered target
2. use `analysis.json` when you want flow/process detail plus enrich/rerank
   inputs
3. treat `report.json` as a richer rendered report surface, not as the primary
   long-lived automation schema
4. use `/v1/latest/targets` to enumerate machine-stable target routes
5. consume `operator_guidance_*` before inventing a separate "next action"
   layer
6. treat augmentations as additive, not as replacements for the core diagnosis

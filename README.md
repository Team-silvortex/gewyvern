# gewyvern v2.8.x

[![CI](https://github.com/Team-silvortex/gewyvern/actions/workflows/ci.yml/badge.svg)](https://github.com/Team-silvortex/gewyvern/actions/workflows/ci.yml)

<p align="center">
  <strong>Gewyvern</strong> ·
  <a href="LESERPENT.md">Leserpent</a> ·
  <a href="docs/leselang-language.md">Leselang</a> ·
  <a href="docs/index.md">Documentation</a> ·
  <a href="https://github.com/Team-silvortex/gewyvern/releases/latest">Download</a>
</p>

<p align="center">
  <img src="docs/assets/branding/gewyvern-logo-v1.svg" alt="gewyvern logo" width="240">
</p>

Protocol-aware local network debugging runtime driven by eBPF fragments,
`gewylang` packages, and deterministic runtime surfaces.

`gewyvern` is not trying to be a long-running observability platform. The
current shape is a single-host, window-bounded debugger/runtime that:

- composes eBPF fragments into an attach plan
- ingests structured kernel facts
- reconstructs transport flows and higher-level program flows
- derives deterministic reason chains
- exports replayable JSON, HTML reports, and API-backed runtime surfaces

The repository now also carries the nearby stack pieces that make the debugger
usable as a system:

- `gewyvern`: Linux/eBPF-oriented runtime, compiler front end, protocol
  registry, persistence, config, logging, certificates, and runtime API
- `etragon`: optional, incubating auxiliary analysis engine driven by external
  APIs or local model services; no in-house model-training stack is required
- [`leserpent`](LESERPENT.md): cross-platform control plane with Orchestra and
  independent child UI windows for coordinating multiple Gewyvern instances

Together these pieces form a replayable, protocolized network debugging
fabric. Gewyvern owns observed truth, `leserpentd` owns durable control truth,
Leselang makes GUI/CLI/code intent equivalent, and every renderer remains
replaceable. The canonical system map and the project's distinct advantage
zone live in [the architecture blueprint](docs/architecture-blueprint.md).

The native Leselang foundation is maintained in the independent MIT-licensed
[Leselang repository](https://github.com/Team-silvortex/leselang). This checkout
pins its Git revision and owns the Leserpent integration, not a second language
core. Start at the [repository map](docs/monorepo-stack.md) for source ownership
and the [field-validation handoff](docs/field-validation.md#post-split-handoff)
for the next Gewyvern validation campaign.

The long-term direction is:

- fragments are the embryo of runtime IR
- templates compose fragments plus runtime policies
- DSL should compile into template bindings plus fragment parameters
- protocol behavior should eventually be driven by a DSL over that IR
- all protocol behavior should stay grounded in existing eBPF fragment templates,
  not ad hoc generated kernel bytecode

## Start Here

If you want the shortest path into the current system:

```bash
# Check and build the Rust, control, and desktop stacks
cargo dev doctor
cargo dev version check
cargo dev check
cargo dev build

# Confirm the installed release
gewyvern --version

# Discover built-in protocol coverage
cargo run -- --list-protocols
cargo run -- --list-entries quic

# Triage built-in demo targets in a plain terminal (no live capture)
cargo run -- --scan-all --debugger-console

# Run one built-in protocol path
cargo run -- --protocol mysql --entry session --json --summary-only
cargo run -- --protocol mysql --entry session --report-format html --out /tmp/mysql-session-report.html

# Sweep the default built-in protocol set
cargo run -- --scan-all --json --summary-only

# Render the same sweep as a visual HTML report
cargo run -- --scan-all --summary-only --report-format html --out /tmp/gewyvern-scan-report.html

# Validate startup, malformed input recovery, logging, shutdown, and cleanup
bash scripts/validation/runtime_lifecycle_validation.sh

# Start a bounded runtime API surface for local inspection
cargo run -- --protocol http --entry request --serve \
  --tcp-socket 127.0.0.1:9000 \
  --api-socket 127.0.0.1:9100 \
  --json --summary-only --max-sessions 1

# Compile a DSL file or package without starting the runtime
cargo run -p gewyc -- dsl/http_request_path.gewy --json
```

For a human-readable first look, `--debugger-console` shows the highest-priority
target, why it was selected, and how to open its `--debug-session`. With a
socket, custom DSL, or filtered input, keep the original input options when
switching views. Use `--debugger-console --json` for scripts and full fields.

`--summary-only --json` is now the fastest operational view: it includes a
`protocol_flows` array and `process_network_profiles` summary that show whether
each matched protocol path is healthy or currently stuck at a missing
transition. `--report-format html` renders the same single-target or full scan
as a visual report. When `--api-socket` is active, the runtime also exposes
machine surfaces such as `/health`, `/v1/runtime/resilience.json`,
`/v1/protocols`, protocol catalog snapshots, certificate state, and latest
session data.

## Status

- project version: `2.8.x`
- stage: stable community release, with the Gewyvern debugger core and
  Rust Leserpent/Leselang control plane shipped as one protocolized system
- protocol analysis: TCP and UDP from supplied facts; live UDP capture plus
  [HTTP/1.1 first status](docs/live-http-status.md),
  [rolling request timing](docs/live-http-status.md#rolling-window),
  [Redis RESP2 reply framing](docs/live-redis-resp.md),
  [PostgreSQL backend events](docs/live-postgres.md),
  [Memcached binary replies](docs/live-memcached.md),
  [MySQL classic replies](docs/live-mysql.md) and
  [MQTT 3.1.1 broker frames](docs/live-mqtt.md) on Linux IPv4 loopback.
  These TCP commands emit metadata, not arbitrary streams.
- protocol registry coverage: 70 protocol families and 363 package entries
  under `protocols/`
- input modes: demo facts, Unix/TCP fact sockets, and opt-in
  [Linux eBPF UDP capture](docs/live-udp-capture.md) for a workload cgroup and port
- Linux probe support: tracepoint, kprobe, tc ingress smoke/probe paths
- replay: deterministic for exported sessions
- DSL shape: pipeline-driven `gewylang` stable subset
- package shape: `gewy.pkg` manifest + `main.gewy` entry + pipeline
  `include(...)` expansion
- package resolution: `gewyc lock` emits a resolved `gewy.lock` snapshot
- runtime lifecycle: validated startup, malformed input recovery, structured
  log evidence, explicit API shutdown, stop behavior, and temp cleanup
- persistence: latest snapshots plus minor-line history artifacts under the
  standard state root
- config and state layout: documented standard paths with env overrides and
  legacy fallback behavior
- security posture: loopback-first local runtime, protected remote API use
  only when explicit remote bind and runtime admin-token requirements are both
  satisfied, plus certificate policy/state surfaces
- workspace shape: independent language contract/front-end closures, explicit
  Gewyvern and Leserpent binding adapters, product-neutral native foundations,
  plus replaceable clients under `apps/`
- protocol registry shape: scanned gewy project packages under `protocols/`

## Open Source Core Guarantee

All current primary capabilities are MIT-licensed, open source, and free. This
includes the Gewyvern debugger/runtime, GewyLang compiler and protocol library,
Rust Leserpent domain/protocol/runtime/daemon/CLI crates, Leselang language and
GUI automation crates, the self-hosted Web console, Avalonia desktop client,
mobile client source, local and remote orchestration, reverse deployment,
runtime workspaces and debugger, diagnostics, localization, and the Learning
Center.

No Team Silvortex account or subscription may gate, meter, or reclassify these
existing capabilities. A future subscription may cover only a newly introduced
hosted service extension; it cannot remove a current capability from the free
self-hosted product. Endpoint credentials still protect daemon authority and
are unrelated to payment or account status. The exact machine-readable policy
is [project/product/open-source-core.json](project/product/open-source-core.json).

## Current Release Line

`gewyvern` is no longer just a convergence story. The current line is:

- historical validation baseline: `v0.10.0`
- current release line: `v2.8.x`, with `v2.8.4` as the current shared release
- completed seal: the ten-slot `v1.20.0` through `v1.20.9` stabilization window
- current focus: make Linux capture loss and shutdown visible and preserve
  committed history across interruptions. See the [field results](docs/field-findings.md)
  for tested failure modes and the limits of that evidence.

The 2.0 seal completes the declared Gewyvern/Leserpent/Leselang function chain.
Existing regression and security gates remain required after release; broader
host/device matrices, production signing/notarization, future hosted-account
proof, and long-tail native-speaker review are independent post-2.0 tracks.

The `1.0.0` seal established the trust baseline. The `2.0.0` release preserves
that baseline and ships the surrounding system: stable CLI/runtime and
DSL/compiler boundaries, reliable HTML/JSON/API reporting, predictable
operational performance, clean lifecycle behavior, and the Rust
Leserpent/Leselang architecture.

Primary release-line shelves:

- [ROADMAP.md](ROADMAP.md)
- [Current maintenance notes](docs/history/v2.8.x.md)
- [docs/history/v2.0.0-release-notes.md](docs/history/v2.0.0-release-notes.md)
- [project/release/leserpent-2-patch-seal.json](project/release/leserpent-2-patch-seal.json)
- [docs/history/v1.0.0-release-notes.md](docs/history/v1.0.0-release-notes.md)
- [docs/v0.14-posture.md](docs/v0.14-posture.md)
- [docs/history/index.md](docs/history/index.md)
- [docs/history/v1.0.0.md](docs/history/v1.0.0.md)
- [docs/history/v0.19.x.md](docs/history/v0.19.x.md)
- [docs/machine-contract.md](docs/machine-contract.md)
- [docs/security-posture.md](docs/security-posture.md)
- [docs/service-behavior.md](docs/service-behavior.md)
- [docs/book/reference-runtime-layout.md](docs/book/reference-runtime-layout.md)
- [docs/book/reference-runtime-config.md](docs/book/reference-runtime-config.md)
- [docs/book/reference-runtime-events.md](docs/book/reference-runtime-events.md)

## Supported Protocol Families

- Web, secure transport, media, and proxying:
  HTTP, HTTPS, TLS, QUIC, HTTP/3, Hysteria 2, RTSP, SIP, SOCKS5
- Name resolution and local discovery:
  DNS, DNS-over-TCP, mDNS, SSDP
- L2/L3 discovery, routing, tunnels, and network control:
  ARP, NDP, ICMP, ICMPv6, DHCP, NTP, BGP, OSPF, GRE, GTP-U, IPsec,
  WireGuard, VXLAN, Geneve, L2TP, PPTP, STUN, CoAP, RADIUS, SNMP
- Data stores, brokers, queues, and cache access:
  Redis, Memcached, PostgreSQL, MySQL, MQTT, AMQP, Kafka, NATS
- Mail, identity, directory, file-transfer, and remote desktop/access:
  SMTP, IMAP, POP3, LDAP, Kerberos, FTP, SSH, SMB, RDP

Most built-in entries model a concrete program-network path such as
request/response, auth/query, relay setup, or publish/ack, rather than only
matching a port number.

For the full operator-facing protocol shelf, use
[docs/book/reference-protocol-volume.md](docs/book/reference-protocol-volume.md)
and
[docs/book/reference-protocol-standard-library.md](docs/book/reference-protocol-standard-library.md).

## Repository Shape

This repository is easier to read as one ecosystem workspace with clear
responsibility boundaries:

- [Cargo.toml](Cargo.toml)
  Root workspace manifest.
- [src](src)
  Runtime, IR, GewyLang semantic-host adapter, export/replay, loader, and built-in CLI.
- [src/bin](src/bin)
  Helper binaries such as socket senders used by local/runtime demos.
- [crates/gewyc](crates/gewyc)
  Dedicated `.gewy` compiler CLI surface.
- [crates/gewylang-contract](crates/gewylang-contract)
  Product-independent GewyLang identity, stage versions, and source bounds.
- [crates/gewylang-compiler](crates/gewylang-compiler)
  Product-independent GewyLang function expansion, canonical lowering, and
  explicit semantic-host and binding-materializer interfaces.
- [crates/gewylang-ir](crates/gewylang-ir)
  Product-independent Binding IR, Analysis IR, diagnostics, and history
  projection values plus the compiler projection-host contract.
- [crates/gewylang-syntax](crates/gewylang-syntax)
  Product-independent GewyLang source loading, package graph, AST, parser, and
  frontend summaries.
- [crates/leselang-host-contract](crates/leselang-host-contract)
  Product-independent Leselang host ABI shared with explicit product adapters.
- [apps/etragon](apps/etragon)
  Nearby diagnosis-partner sidecar crate; follows the root `gewyvern` version.
- [apps/leserpent](apps/leserpent)
  Cross-platform control plane application; follows the root `gewyvern` version.
- [dsl](dsl)
  Built-in protocol and debugging DSL files.
- [protocols](protocols)
  Registry-style gewy protocol packages scanned into built-in protocol entries.
- [tests](tests)
  TDD coverage for runtime, fragments, templates, compiler, and Linux smoke.
- [docs](docs)
  System, architecture, DSL, validation, packaging, and release guides.
- [ebpf](ebpf)
  Current hand-written eBPF fragment sources and smoke assets.
- [docker](docker)
  Headless Linux dev/smoke environment support.
- [scripts](scripts)
  Grouped operator helpers:
  `packaging/`, `validation/`, `demos/`, `linux/`, `perf/`, and `history/`.
- [packaging](packaging)
  Native Linux packaging templates for DEB/RPM metadata.

## Documentation Entrypoints

Use [docs/index.md](docs/index.md) as the single documentation entry. It routes
by runtime, GewyLang, protocols, operations, or project maintenance without
duplicating subject content.

Fast paths: [tutorial shelf](docs/book/tutorials.md),
[first real run](docs/book/tutorial-first-run.md),
[first Leserpent Desktop session](docs/book/tutorial-leserpent-desktop.md),
[security checklist](docs/book/how-to-security-checklist.md), and
[development](docs/development.md).

## Main Entrypoints

Script naming guide used in this repo:

- `roundtrip`: one narrow end-to-end consumption path
- `smoke`: one lightweight existence or bring-up check
- `validation`: one grouped stability check with explicit expectations
- `summary`: one wrapper that runs several narrower validations in order

Directory split used under [`scripts`](scripts):

- `scripts/packaging/`
  Build, install, packaged validation, and release-gate entrypoints.
- `scripts/validation/`
  Runtime, registry, field, and multi-module stability checks.
- `scripts/demos/`
  Narrow roundtrip demos for sockets, external engines, and training datasets.
- `scripts/linux/`
  Linux eBPF attach/kprobe/tc smoke helpers.
- `scripts/perf/`
  Benchmark convenience wrappers.
- `scripts/history/`
  Historical artifact/render helpers.

If you want the shortest goal-based script map instead of the full shelf below,
use [docs/script-entrypoints.md](docs/script-entrypoints.md).

Core CLI and test entrypoints:

- `cargo dev doctor` / `cargo dev check` / `cargo dev build`
  Check the local toolchain, run the fast unlinked edit loop, or produce the
  locked cross-stack outputs in parallel.
- `cargo run -- ...`
  Start the main `gewyvern` runtime CLI.
- `cargo run -p gewyc -- ...`
  Compile or inspect `.gewy` files without starting a runtime session.
- `cargo run -p gewyc -- init my_app`
  Scaffold a minimal gewy package.
- `cargo run -p gewyc -- lock my_app`
  Resolve a gewy package manifest into a `gewy.lock` snapshot.
- `cargo test --workspace`
  Main regression path for the whole workspace.
- `cargo dev package desktop` / `cargo dev deploy desktop`
  Build, ad-hoc sign, verify, and optionally install the macOS NativeAOT app.
  Supplying `--identity 'Developer ID Application: ...'` together with
  `--notary-profile PROFILE` switches the same atomic workflow to strict
  preflight, Developer ID signing, notarization, stapling, and Gatekeeper
  verification.
- `cargo dev package control` / `cargo dev deploy control`
  Build the Linux x86-64 Leserpent NativeAOT control bundle with its Rust
  bridge and daemon, exact SHA-256 inventory, atomic publication, and checked
  immutable-release installation. Add `--reuse` to deploy an existing bundle
  only after full revalidation.

Packaging entrypoints:

The `cargo dev` layout preview runs on the current host. On macOS the
container-heavy shell entrypoints run on the configured Linux server by default
and synchronize their evidence back. See
[remote Docker execution](docs/remote-docker.md).

- `cargo dev package linux --format layout`
- `bash scripts/packaging/build_packages.sh --layout-only` (lower-level)
- `bash scripts/packaging/build_packages_in_container.sh --format all`
- `bash scripts/packaging/package_install_smoke.sh`
- `bash scripts/packaging/container_runtime_validation.sh`
- `bash scripts/packaging/container_validation_summary.sh`
- `bash scripts/packaging/release_container_check.sh`
- `bash scripts/packaging/release_gate.sh`

Validation and integration entrypoints:

- `bash scripts/validation/registry_validation.sh`
- `bash scripts/validation/high_frequency_validation.sh`
- `bash scripts/validation/runtime_operator_validation.sh`
- `bash scripts/validation/runtime_lifecycle_validation.sh`
- `bash scripts/validation/pathological_container_validation.sh`
- `bash scripts/validation/three_module_stack_smoke.sh`

Roundtrip demos:

- `bash scripts/demos/socket_roundtrip_demo.sh /tmp/gewyvern.sock udp /tmp/gewyvern-out.json unix`
- `bash scripts/demos/external_engine_roundtrip_demo.sh 127.0.0.1:9900 127.0.0.1:9910 udp /tmp/gewyvern-analysis.json /tmp/external-engine-augmentations.json`
- `bash scripts/demos/training_dataset_roundtrip_demo.sh 127.0.0.1:9910 /tmp/gewyvern-training-roundtrip`

Performance and history helpers:

- `bash scripts/perf/benchmark_summary.sh`
- `bash scripts/history/render_minor_line_ir_snapshot.sh`

## Capability Snapshot

The current line is already useful for:

- bounded standalone debugging through CLI or `--serve`
- scanned protocol-package resolution from `protocols/`
- deterministic JSON, HTML, and runtime API reporting surfaces
- compiler-front-end and IR inspection through `gewyc`
- explicit runtime lifecycle validation for startup, recovery, stop, logs, and
  cleanup
- packaged `deb` and `rpm` validation and release gating
- protocolized multi-runtime authority through `leserpentd`
- equivalent GUI, CLI, and Leselang control through one command/query contract
- optional append-only advisory collaboration with `etragon`

For the deeper durable shelves behind those capabilities, use:

- [docs/architecture-blueprint.md](docs/architecture-blueprint.md)
- [docs/system.md](docs/system.md)
- [docs/dsl.md](docs/dsl.md)
- [docs/dsl-syntax.md](docs/dsl-syntax.md)
- [docs/gewylang-llm-guide.md](docs/gewylang-llm-guide.md)
- [docs/gewylang-style.md](docs/gewylang-style.md)
- [docs/dsl-reference.md](docs/dsl-reference.md)
- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-protocol-volume.md](docs/book/reference-protocol-volume.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
- [docs/book/reference-runtime-layout.md](docs/book/reference-runtime-layout.md)
- [docs/service-behavior.md](docs/service-behavior.md)

## Core Model

`Template` is now effectively:

```text
Template = Fragment Set + Window Profile + Reason Profile + Program Model
```

Where:

- `Fragment Set` decides what kernel/userland evidence can exist
- `Window Profile` decides session materialization bounds
- `Reason Profile` decides how L1/L3 reasoning is derived
- `Program Model` is the current embedded IR-like rule layer for materializing
  `program_flows`

The runtime pipeline today is:

```text
Template
  -> Fragment Registry
  -> Attach Planner
  -> Fact Stream
  -> Transport Flows
  -> Program Flows
  -> Reason Chains
  -> Runtime API / Export JSON / HTML Report
  -> Latest + History Snapshots
  -> Deterministic Replay
```

For the runtime/IR narrative behind this pipeline, use:

- [docs/book/explanation-gewy-to-runtime.md](docs/book/explanation-gewy-to-runtime.md)
- [docs/book/explanation-gewylang-to-ir.md](docs/book/explanation-gewylang-to-ir.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Command Recipes

The detailed command shelf now lives in:

- [docs/cli-recipes.md](docs/cli-recipes.md)
- [docs/script-entrypoints.md](docs/script-entrypoints.md)

If you are learning the CLI for the first time, the best paired reading order
is:

1. [docs/book/tutorial-first-run.md](docs/book/tutorial-first-run.md)
2. [docs/cli-recipes.md](docs/cli-recipes.md)
3. [docs/book/how-to-validate-runtime-surface.md](docs/book/how-to-validate-runtime-surface.md)

## Development

The contributor workflow shelf is intentionally separated:

- [docs/development.md](docs/development.md)
- [docs/performance-baselines.md](docs/performance-baselines.md)
- [docs/headless-linux.md](docs/headless-linux.md)

Use these instead of treating the README as the command notebook.

## Important Current Boundaries

- the core runtime and shared machine contracts are stable; selected `2.0`
  control-plane and platform-release surfaces remain explicitly evolving
- eBPF programs are still hand-written C, not generated from IR
- `ProgramModel` is now DSL-driven for the built-in path templates, but the IR
  surface is still intentionally small and evolving
- `ProgramFlow.operation` can now carry template-defined custom ids, but the rule
  surface is still intentionally small
- the intended DSL compile target is `template + fragment params`, not eBPF bytecode
- protocol specialization is currently biased toward flow evidence that can be
  expressed through the shared datagram/socket/route IR, not arbitrary payload
  parsers in kernel space
- program-flow reconstruction is still intentionally small and conservative
- local Unix/TCP socket live tests are ignored in restricted environments that
  do not allow bind permissions
- `tc egress` is not implemented yet in the real Linux probe path

## Repo Docs

All current documentation starts at [docs/index.md](docs/index.md). Historical
release evidence is intentionally separated under
[docs/history](docs/history/index.md).

## Near-Term Direction

The next meaningful step is not a new unrelated capability family. It is to
deepen the evidence-to-action loop: preserve deterministic evidence and replay,
remove reverse utility dependencies, shrink compatibility-owned authority,
and keep GUI, CLI, and Leselang behavior equivalent as physical-machine and
community validation expands. The system thesis lives in
[the architecture blueprint](docs/architecture-blueprint.md); concrete work is
tracked in [ROADMAP.md](ROADMAP.md).

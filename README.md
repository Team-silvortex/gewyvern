# Gewyvern & GewyLang v2.10.x

[![CI](https://github.com/Team-silvortex/gewyvern/actions/workflows/ci.yml/badge.svg)](https://github.com/Team-silvortex/gewyvern/actions/workflows/ci.yml)

<p align="center">
  <strong>Gewyvern</strong> ·
  <a href="GEWYLANG.md">GewyLang</a> ·
  <a href="LESERPENT.md">Leserpent</a> ·
  <a href="docs/leselang-language.md">Leselang</a> ·
  <a href="docs/index.md">Documentation</a> ·
  <a href="docs/history/index.md">Release history</a>
</p>

<img align="right" src="docs/assets/branding/gewyvern-logo-v1.svg" alt="Gewyvern" width="116">

**Gewyvern is a network debugger. [GewyLang](GEWYLANG.md) is the language
you use to tell it what to look for.** Describe the steps you expect in a
protocol exchange. Gewyvern compares them with events from Linux eBPF or
supplied data and shows where the evidence runs out.

**[Try GewyLang in your browser](https://team-silvortex.github.io/gewyvern/)** ·
[Run the CLI](#run-it-locally) · [Tour the language](GEWYLANG.md) ·
[Write .gewy with an AI agent](docs/gewylang-agent.md) ·
[See live capture coverage](docs/protocol-capability-map.md)

## Start Here

**Did Cassandra return an error?** Here is the entry point of a real
[GewyLang program](protocols/cassandra/error/main.gewy). It calls a function
that defines what would count as an error reply within a five-second window.

```gewy
template :cassandra_error_path
|> window :default_5s
|> use :cassandra_error_rules
|> param :sock_lineage_fragment.capture_comm, true
```

**Compile the question.** `gewyc` resolves the function into three rules
for tracking the exchange and three for explaining it. Here's part of the
compiler output:

```text
window=default_5s duration_ms=5000 lateness_ms=200
reason=declarative:cassandra_error_path_reason rules=3
program_model=cassandra_error_path_dsl_model operation=cassandra_error rules=3
```

**Check the evidence.** Run that same file against Gewyvern's built-in
events. The debugger stops short of claiming a server error:

```text
Input: demo facts (not live traffic)
Focus: scan:cassandra:error [needs evidence]
Why: the current conclusion depends on missing runtime evidence
Missing transition: resolve_cluster->receive_error
```

The HTML report shows the last observed phase separately from the step
the program expected next:

![Gewyvern demo report: route resolution was observed, but the transition to receive_error is missing.](docs/assets/gewyvern-cassandra-report.png)

**Missing evidence is not proof of a server error or a timeout.** What if
we asked about a successful reply instead? [Compare ERROR with RESULT](GEWYLANG.md#compare-two-programs)
to see exactly which two predicates change and how the diagnosis follows.

In the [playground](https://team-silvortex.github.io/gewyvern/), keep `error.gewy`
open and switch the input from **ERROR** to **RESULT**. Notice which
stage disappears. The Rust compiler and replay engine run in your tab;
no source is uploaded. [Build the offline file](apps/gewylang-playground/README.md#build-the-single-file).

## Run It Locally

On macOS or Linux, use a recent stable Rust toolchain with Cargo, Git and
a native C toolchain. The first build downloads dependencies. This demo
needs no root privileges, Cassandra server, daemon, account or live capture.

```bash
git clone --depth 1 https://github.com/Team-silvortex/gewyvern.git
cd gewyvern
cargo build --locked --profile lean -p gewyc -p gewyvern --bin gewyc --bin gewyvern
./target/lean/gewyc protocols/cassandra/error/main.gewy
./target/lean/gewyvern --dsl protocols/cassandra/error/main.gewy --debugger-console
./target/lean/gewyvern --dsl protocols/cassandra/error/main.gewy --report-format html --out target/cassandra.html
```

Open `target/cassandra.html` in a browser. The report is self-contained.
The commands use Cargo's default target directory and install nothing
globally. The `lean` profile is a small development build, not a benchmark build.

[Install the two CLIs](docs/book/tutorial-first-run.md#optional-install) ·
[Change a GewyLang parameter](GEWYLANG.md#change-a-parameter) ·
[Run a different protocol](docs/book/tutorial-first-run.md)

## What Can I Inspect?

| Question | Start with |
| --- | --- |
| What exactly counts as a reply? | [GewyLang source, predicates and compiler](GEWYLANG.md) |
| Was a slow HTTP request uploading, waiting for a reply or receiving data? | [Linux HTTP/1.1 timing](docs/live-http-status.md#phase-durations) |
| Can I capture a few seconds from one Linux workload? | [Bounded UDP capture](docs/live-udp-capture.md) |
| Did a saved DNS query get a reply, or is the ID ambiguous? Is this the right run? | [Inspect DNS evidence offline](docs/dns-evidence.md) |
| Which HTTP request was slow? Do the saved summary and client count agree with the observations? | [Inspect HTTP/1.1 evidence offline](docs/http-evidence.md) |
| Which HTTP/2 streams completed, reset or stayed open? Did a grant change stream or connection credit? | [Inspect HTTP/2 evidence offline](docs/http2-evidence.md) |
| Did HTTP 200 hide an RPC error? Do linked terminal statuses agree with the client? | [Inspect gRPC evidence offline](docs/grpc-evidence.md) |
| Did an OTLP export succeed, report rejections or fail despite HTTP 200? | [Check saved OTLP acknowledgements](docs/otlp-evidence.md) |
| Do the client's totals agree with the evidence? What counts as one completion? | [Compare client counts across all 14 offline readers](docs/cli-recipes.md#compare-client-completions) |
| How do I open the same offline result in Leserpent? | [Read a summary or recompute from saved files in the CLI and Hub](docs/leserpent-protocol-review.md) (since 2.10.1) |
| Which Redis replies were errors, and which can be tied to a command? | [Inspect RESP2 evidence offline](docs/redis-evidence.md) |
| Did PostgreSQL reach Ready after an error, and was the transaction still failed? | [Inspect PostgreSQL evidence offline](docs/postgres-evidence.md) |
| Which part of a MySQL execution failed, and when was transaction status next observed? | [Inspect MySQL Classic evidence offline](docs/mysql-evidence.md) |
| Which Memcached replies were errors, and which quiet requests had no observed reply? | [Inspect Memcached binary evidence offline](docs/memcached-evidence.md) |
| Did an MQTT retry continue an earlier QoS exchange after reconnect? | [Inspect MQTT 3.1.1 evidence offline](docs/mqtt-evidence.md) |
| Which Kafka partitions were acknowledged, and was a batch retried? | [Inspect saved Produce exchanges](docs/kafka-evidence.md) |
| Did that AMQP ACK confirm a publish or settle a delivery? Was a rejected message seen again? | [Follow saved AMQP 0-9-1 exchanges](docs/amqp-evidence.md) |
| Did a NATS reply reach the requester, or just another subscriber? | [Trace Core NATS deliveries and queue groups](docs/nats-evidence.md) |
| Which SMTP recipients were included after DATA, and did the next transaction recover? | [Separate RCPT decisions from the final reply](docs/smtp-evidence.md) |
| What can I reproduce from a saved session? | [Runtime and replay](docs/modules/runtime.md) |
| Which protocols have live tests? | [Protocol capability map](docs/protocol-capability-map.md) |

**A real workload.** In a [Linux loopback test with Caddy](docs/live-http-status.md#content-length-batching),
the rolling HTTP/1.1 collector counted 6,295,552 completed exchanges
across eight connections while retaining the last eight exchanges per
connection. That is a measured result for one workload, not a capacity
guarantee. See the [raw comparison](docs/fixtures/gewyvern_http_content_length_linux_x86_64_20261212.json)
for the baseline, CPU costs and limits of the measurement.

## Status

- project version: `2.10.x`
- protocol registry coverage: 70 protocol families and 363 package entries
  under [protocols/](protocols/). These are **programs**, not 70 live packet decoders.
- Input: built-in examples, supplied events over Unix/TCP sockets, or
  opt-in Linux eBPF capture with the required host privileges.
- Live coverage includes [UDP](docs/live-udp-capture.md) and selected
  Linux IPv4 loopback paths for [HTTP/1.1](docs/live-http-status.md),
  [Redis RESP2](docs/live-redis-resp.md), [PostgreSQL](docs/live-postgres.md),
  [Memcached binary](docs/live-memcached.md), [MySQL classic](docs/live-mysql.md)
  and [MQTT 3.1.1](docs/live-mqtt.md). The TCP commands export metadata,
  not arbitrary byte streams.
- Output: terminal diagnostics, replayable session data, JSON, HTML and a
  [local runtime API](docs/service-behavior.md).

<details>
<summary>Explore the protocol library</summary>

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

</details>

## How It Works

```text
.gewy source  ->  compiler  ->  rules and observation window
                                         |
observed events  ------------------------+--> flows and evidence --> report or replay
```

GewyLang composes existing capabilities. The compiler produces inspectable
[intermediate representations](docs/book/explanation-gewylang-to-ir.md),
not arbitrary eBPF bytecode. Linux capture uses [hand-written eBPF](ebpf).
The debugger runs on one host within a bounded observation window.

[Leserpent](LESERPENT.md) coordinates multiple debuggers. Its UI automation
language, [LeseLang](https://github.com/Team-silvortex/leselang), lives in a
separate repository. In this checkout the product and read-only rules host share
the [LeseLang 0.5.3 source pin](docs/leselang-repository-handoff.md#current-version).
[Etragon](apps/etragon) is an optional analysis
assistant. Neither is needed for the example above.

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

- current release line: `v2.10.x`, with `v2.10.1` as the shared workspace version.
- [Current maintenance notes](docs/history/v2.10.x.md) · [Release history](docs/history/index.md)
- [Build the CLIs from source](#run-it-locally) or
  [package them for Debian or RPM-based systems](docs/packaging.md).

## Documentation Entrypoints

Start with the [documentation index](docs/index.md) or choose a task:

- [Write your first package](docs/book/tutorial-gewylang-package.md) · [Language reference](docs/modules/gewylang.md)
- [Run the CLI](docs/cli-recipes.md) · [First Leserpent Desktop session](docs/book/tutorial-leserpent-desktop.md)
- [Compare captures across instances](LESERPENT.md#compare-connected-captures) · [Interpret the timeline](LESERPENT.md#read-the-timeline)
- [Continue after changing an input](LESERPENT.md#continue-after-an-edit) · [Resume a review after reopening](LESERPENT.md#continue-after-reopening)
- [Build and test](docs/development.md) · [Script entrypoints](docs/script-entrypoints.md) · [Performance baselines](docs/performance-baselines.md)
- [Architecture](docs/architecture-blueprint.md) · [Repository map](docs/monorepo-stack.md) · [Roadmap](ROADMAP.md)
- [Field results](docs/field-findings.md) · [Validation handoff](docs/field-validation.md#post-split-handoff) · [Security checklist](docs/book/how-to-security-checklist.md)

<details>
<summary>More CLI examples</summary>

```bash
# Discover built-in protocol coverage
cargo run -- --list-protocols
cargo run -- --list-entries quic

# Triage built-in demo targets in a plain terminal (no live capture)
cargo run -- --scan-all --debugger-console

# Run one built-in protocol path
cargo run -- --protocol mysql --entry session --json --summary-only
cargo run -- --protocol mysql --entry session --report-format html --out /tmp/mysql-session-report.html

# Compile a DSL file or package without starting the runtime
cargo run -p gewyc -- dsl/http_request_path.gewy --json
```

Use `--debug-session` in place of `--debugger-console` for a focused view.
Keep the same input options. Use `--debugger-console --json` for scripts.

</details>

<details>
<summary>Workspace and developer commands</summary>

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
- `cargo dev cache`
  Preview local Cargo caches without removing binaries or reports. See
  [workspace hygiene](docs/development.md#workspace-hygiene) before trimming.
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

</details>

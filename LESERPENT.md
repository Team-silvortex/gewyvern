# Leserpent v2.9.x

<p align="center">
  <a href="README.md">Gewyvern</a> ·
  <a href="GEWYLANG.md">GewyLang</a> ·
  <strong>Leserpent</strong> ·
  <a href="docs/leselang-language.md">Leselang</a> ·
  <a href="docs/index.md">Documentation</a> ·
  <a href="docs/history/index.md">Release history</a>
</p>

<p align="center">
  <img src="assets/branding/leserpent-icon.png" alt="Leserpent feathered serpent icon" width="220">
</p>

<p align="center">
  Cross-platform Orchestra, deployment, and automation control plane for
  Gewyvern fleets.
</p>

Leserpent turns independent Gewyvern debuggers into one manageable system. It
provides a native desktop Hub, self-hosted Web console, Rust CLI, daemon
authority, remote deployment workflow, and Leselang automation surface without
moving network-debugging authority out of Gewyvern.

All capabilities shipped in the 2.0 open core are MIT-licensed and usable
without a Team Silvortex account. Credentials protect infrastructure authority;
they are not a subscription gate.

## System Model

```text
Avalonia desktop / Web / Rust CLI / Leselang
                    |
                    | typed command, query, UI, and effect contracts
                    v
          one or more leserpentd authorities
                    |
                    | each authority manages many runtimes
                    v
       Gewyvern service per kernel or container instance
                    |
                    v
          Linux network-debugging and eBPF evidence
```

- One kernel or container instance maps to one Gewyvern debugging service.
- One `leserpentd` manages multiple Gewyvern services and owns one authenticated
  control and Web endpoint.
- One Leserpent client can manage multiple independent `leserpentd` authorities.
- Avalonia, Web, CLI, and Leselang use the same protocol operations instead of
  maintaining separate control semantics.
- Reverse deployment first installs or connects a `leserpentd`, then uses that
  authority to provision, inspect, or retire Gewyvern runtimes.

## Start Here

1. Follow the [first desktop session](docs/book/tutorial-leserpent-desktop.md)
   to build and launch the Hub from source on macOS or Linux.
2. Choose Local Orchestra to explore the Hub, or connect an existing daemon.
3. To deploy a new daemon and its first runtime, follow the
   [remote deployment lab](docs/book/tutorial-remote-deployment-lab.md).

The Hub is the normal entry point. An account is optional, and the application
does not require a remote connection before local Orchestra can be used.

### Compare Saved Captures

In a build from this checkout, open **Hub → Compare captures**. Use
`east/dns` and `west/dns` as labels and select [sample A](docs/examples/dns-saved-a.json)
and [sample B](docs/examples/dns-saved-b.json). These are synthetic, reduced
UDP/53 observations, not complete replay bundles. The event spans overlap.
Enter `1797163200136` as the cutoff: only A now predates it. Clear B and
compare again: A remains readable and B is marked missing.

The CLI uses the same Rust reader. Neither entry starts a service or uses
Team, daemon or deployment credentials.

```sh
cargo build --locked --profile lean -p leserpent-cli -p leserpentd
./target/lean/leserpent --json evidence compare east/dns docs/examples/dns-saved-a.json west/dns docs/examples/dns-saved-b.json
```

Use the bundled `leserpentd` or, when running the desktop from source,
set `LESERPENT_DAEMON_PATH` to the absolute path of that build's
`target/lean/leserpentd`. The desktop invokes its one-shot local reader,
not a running daemon or remote endpoint. See [comparison limits and exit codes](docs/leserpent-2-roadmap.md#read-only-evidence-comparison).

### Check A Comparison With Lese

In **Compare captures**, choose [dns-overlap.lese](docs/examples/dns-overlap.lese)
and compare the two samples above. The rule asks whether the recorded spans
overlap **and** the two exports have the same number of facts. It passes on
the pair and rejects a missing or stale peer without reading its counters.
The evidence assessment stays visible independently of the rule.

The desktop package builds the [LeseLang 0.5.1 evaluator](apps/leserpent-lese/README.md).
For a CLI checkout, run the
previous build and then:

```sh
cargo build --locked --profile lean --manifest-path apps/leserpent-lese/Cargo.toml --target-dir target
./target/lean/leserpent-lese --catalog
./target/lean/leserpent --json evidence compare east/dns docs/examples/dns-saved-a.json west/dns docs/examples/dns-saved-b.json --lese-check docs/examples/dns-overlap.lese
```

Expect `lese_check.status=passed` and three reads. Add
`--since-ms 1797163200136` for `gaps`, `rejected` and one read. See the
[read-only Lese host](apps/leserpent-lese/README.md) for supported operations,
limits and the distinction from existing daemon automation.

### Check A Hub Card With Lese

Open **Lese check** on a daemon card in the desktop Hub, then **Run check**.
The [built-in rule](docs/examples/hub-live.lese) reads the topology phase.
Only if it is `live` does it check whether Refresh is enabled. A pass means
both were true for this view. It does not refresh the card or test connectivity.
Cached and retained snapshots reject the example after just one observation.

To see what the Hub filter did, filter to one runtime, open its daemon's
check and replace the example with:

```lese
fn main() =
  bind(row: gui.find(name: "visible_runtime_count"),
    body: bind(count: gui.observe(target: row, field: "value"),
      body: eq(left: count, right: "1")))
```

Compare with `runtime_count`, which counts the full snapshot, not the six-row
preview. Use **Reset example** to go back. Editing or replacing this view
invalidates the result; refreshing another card does not. No account is
required. For source builds use the evaluator build and daemon path above.
See the [card catalog and limits](apps/leserpent-lese/README.md#hub-card-rules).

### Choose A Package To Build

| Goal | Community artifact |
| --- | --- |
| Operate from an Apple Silicon Mac | `Leserpent-<version>-macos-arm64-adhoc.zip` |
| Host the Linux control plane and Web console | `leserpent-control-<version>-linux-x86_64.tar.gz` |
| Install Gewyvern on Debian or Ubuntu | `gewyvern_<version>-1_amd64.deb` |
| Install Gewyvern on an RPM-based x86-64 host | `gewyvern-<version>-1.x86_64.rpm` |

`<version>` is the shared version declared in the root `Cargo.toml`.

The macOS community archive is ad-hoc signed and not Apple-notarized.
For Linux DEB and RPM builds, see [native packaging](docs/packaging.md).

## Build From Source

```bash
cargo dev doctor
cargo dev version check

# macOS NativeAOT desktop application
cargo dev package desktop

# Linux x86-64 NativeAOT control bundle
cargo dev package control

# Native Rust command and daemon surfaces
cargo run --locked -p leserpent-cli -- --help
cargo run --locked -p leserpentd -- --help
```

On macOS, Linux-heavy packaging and validation can use the configured physical
Linux host. See [packaging](docs/packaging.md) and
[remote execution](docs/remote-docker.md) for the reproducible paths.

## What 2.0 Ships

- Hub-first Avalonia desktop experience with Local Orchestra and multiple
  daemon workspaces.
- Independent child workspaces for the Gewyvern runtimes managed by an
  authority.
- Authenticated local IPC and remote HTTPS control through `leserpentd`.
- Credential-handle-based daemon bootstrap and Gewyvern provision, inspect,
  logs, upgrade, rollback, and retirement lifecycles.
- Self-hosted Web console and native Rust CLI over the same authority model.
- Leselang parser, HIR, VM, UI protocol, effect journal, deterministic re-entry,
  and canonical GUI-operation export.
- Persistent Orchestra history, typed recovery, idempotency, audit, and
  fail-closed mutation behavior.
- Official locale catalog and installable language-pack support.

## Platform Posture

- Gewyvern's eBPF data plane remains Linux-only.
- Leserpent itself does not depend on eBPF and is designed as a portable control
  plane.
- macOS and Linux are the primary native 2.0 operator platforms.
- Windows can use the Web console; native Windows packaging remains post-2.0
  work.
- Mobile sources and conformance contracts are present, while broader physical
  mobile release parity remains a later validation track.

## Read Next

- [Leserpent 2.0 architecture](docs/leserpent-2-architecture.md)
- [Leserpent delivery record](docs/leserpent-2-roadmap.md)
- [Native CLI reference](docs/leserpent-cli.md)
- [GUI function chains](docs/leserpent-gui-function-chains.md)
- [Leselang language](docs/leselang-language.md)
- [Current maintenance notes](docs/history/v2.9.x.md)
- [2.0.0 release baseline](docs/history/v2.0.0-release-notes.md)
- [Implementation and compatibility-bridge notes](apps/leserpent/README.md)

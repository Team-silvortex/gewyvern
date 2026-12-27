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

### Compare Connected Captures

**Available since 2.9.5.** Open **Hub → Compare captures → Read from
connected daemons**. Select two instances and click **Compare captures**.
The Hub offers only live instances with a verified authority, not cached
or retained cards. The two selections can belong to one daemon or two.
No file picker, Team account, writer ticket or deployment credential is
required. This reads the latest published UDP windows; it never starts a
collector, refreshes a runtime or changes its settings.

With a configured CLI session, replace `a` and `b` with registered runtime
IDs. Add `@REV` to require an exact runtime revision, or omit it to pin
the revision at the start of the read. The optional cutoff,
[Lese rule](#check-a-comparison-with-lese) and [read-only Harness](#verify-a-timeline-readback)
work in either mode.

```sh
./target/lean/leserpent --json evidence compare-live a b
./target/lean/leserpent --json evidence compare-live a@7 b@11 --since-ms 1797163200136
```

For a second daemon, specify **only the right-hand connection** after the
two IDs. Use its own `LESERPENT_PEER_IPC_TOKEN` for `--peer-socket PATH`,
or `LESERPENT_PEER_REMOTE_TOKEN` for HTTPS. The left side uses the normal
[CLI transport](docs/leserpent-2-roadmap.md#authorized-session-reads).
Never put a token on the command line.

```sh
./target/lean/leserpent --socket "$LESERPENT_SOCKET" --json evidence compare-live dns dns \
  --peer-remote "$PEER_URL" --peer-remote-ca "$PEER_CA"
```

Check each side's `session`, `binding`, and `status` separately.
`observed` means the selected daemon checked that publication, not that
the capture was lossless. A disconnected or changed source leaves its
peer visible and yields `gaps` (exit 3). Refresh the Hub and reselect if
a registration changed. There is no silent fallback to a saved file.

For a live collector, `observed` + `unconfirmed` + `gaps` is expected
until final accounting. A new window may have zero facts while the same
run still reports nonzero cumulative counters. Do not reuse the last
nonempty span. On reconnect, compare these fields separately:

| What changed | What to check on the next successful read |
| --- | --- |
| Transport only | Same daemon authority and collector `run_id`; the publication generation may advance. |
| Daemon restarted, collector stayed up | New authority, same `run_id`. Do not resume an old read ticket. |
| Collector restarted, daemon stayed up | Same authority, new `run_id`. Start a fresh counter series. |

After an unclean daemon stop, a restart against the same database can
report `retry_after_ms`. The remaining owner lease is not proof that the
old process is alive. Check the supervisor before retrying; a live owner
can renew the lease. Do not remove the journal or socket to force a restart.

### Read The Timeline

Both **Compare captures** and `evidence compare-live` show a timeline
automatically. A is the left selection and B the right. In CLI JSON:

| Field under `timeline` | How to read it |
| --- | --- |
| `reported` | Compare the original first and last retained events. `overlap_ms` measures their intersection (zero for a shared endpoint); `separation_ms` measures distance between disjoint spans. Neither is a packet count or a loss estimate. |
| `clock_b_minus_a_ms` | Estimated range of collector B's clock minus A's, in ms. Positive means B is ahead. A range containing zero does not prove synchronization. No range means no usable measurement. |
| `clock_b_minus_a_ms.read_elapsed_ms` | This client's monotonic time to read the pair, not a packet's travel time. Separate CLI and Hub reads can have different uncertainty, even for the same publications. |
| `aligned` | Assuming a stable offset, is the order or overlap the same **throughout** that range? `ambiguous` means it depends on the offset; `unknown_clock` means no usable clock data. |
| `left_gap`, `right_gap` | A missing read, status-only input, empty window, failed/incomplete capture or span before the cutoff. Inspect that side's status and counters. Do not fill the gap with a previous span. |

For example, A records 10:00:00–10:00:02 and B records
09:59:52–09:59:54. If B's clock is estimated to be 7.9–8.1 seconds
behind A, the recorded spans are separate but the estimated spans
overlap. The Hub's ticks stay on the **original** scale. They mark only
the first and last event, not continuous coverage.

For a gap, check the affected side before comparing times:

- `empty_window`: the latest published window has no events. The run can
  still have a nonzero `retained` total. Check the next generation.
- `no_capture`: inspect that side's `session`. An unavailable source
  supplies no current counters, not zero counters.
- `incomplete`: the recorded spans may still be visible, but alignment is
  withheld. A later window without new loss does not reset the run's totals.

See the [two-collector examples](docs/leserpent-2-roadmap.md#live-collector-timeline).
This is not request matching, one-way latency, proof of delivery or
causality (`causality: "not_established"`). A plausible overlap cannot
upgrade `assessment: "gaps"`. The [calculation](docs/leserpent-2-roadmap.md#cross-instance-timeline)
never changes the cutoff, Boolean rule input or CLI exit status. A saved
export alone carries no live calibration.

### Verify A Timeline Readback

**Available since 2.9.6.** In **Hub → Compare captures**,
compare two sources. Below the timeline, review **Lese Harness · Timeline**
and choose **Verify readback**. The card reads the displayed intervals,
clock estimate and gaps once, locally. It does not refresh either daemon.
Changing a selection, comparing again, cancelling or closing the window
discards the old visit, even if the next view has the same numbers.

Use the same card from the CLI after building the
[local evaluator](apps/leserpent-lese/README.md#timeline-harness):

```sh
./target/lean/leserpent-lese --harness-catalog
./target/lean/leserpent --json evidence compare east/dns docs/examples/dns-saved-a.json west/dns docs/examples/dns-saved-b.json --lese-harness timeline
```

Replace the second file with `-`. Expect **both**
`lese_harness.status=verified` and `assessment=gaps` (exit 3): Lese
faithfully read a missing side. Verification confirms the read, **not**
clock synchronization, causality, or capture health. To review a connected
comparison, append `--lese-harness timeline` to `evidence compare-live`.
The optional [Boolean rule](#check-a-comparison-with-lese) remains separate.
An unavailable evaluator or unverified receipt gives exit 2 with the
comparison intact. Omit the flag to skip the visit entirely.
See the [two-guest readback results](docs/leserpent-2-roadmap.md#harness-readback-trial)
for examples where the clocks disagree or a source is missing.

### Propose One Timeline Read

**Since 2.9.6, Hub only.** In the same panel, expand **OpenAI · One-row
proposal**. The direct **Verify readback** button and CLI flag above still
work offline and never ask a model.

1. **Prepare card** locally. Review the instructions and the random request
   ID, row names and read limits. A gap name discloses that a side has a gap,
   not why. No values, file names, daemon IDs, account details or UI tree
   are in the prompt.
2. Choose **Ask OpenAI once** for one potentially billable
   [Responses API](https://developers.openai.com/api/docs/guides/structured-outputs?api-mode=responses)
   request to `gpt-5.4-mini`. Alternatively, paste a JSON proposal from
   another planner and choose **Check pasted proposal**. Pasting does not
   contact OpenAI. Neither action runs the proposed program.
3. Inspect the locally checked **target and Lese source**. Choose
   **Approve one read** to run only that program against that row. Or
   cancel. A new comparison, cancellation or provider failure needs a
   fresh card. Cancellation discards the answer, not necessarily the cost
   of an already submitted request. There is no automatic retry.

For the API option only, choose **Set OpenAI key** before preparing a card.
Use a dedicated [project key](https://platform.openai.com/api-keys)
restricted to **Model capabilities → Responses → Write**. Choose a short
expiration and low spending cap. **Save in system vault** saves or replaces
only the local entry (macOS Keychain generic password or Linux Secret
Service: service `org.gewyvern.leserpent.openai`, account `timeline`).
It neither calls OpenAI nor revokes an older key at the provider. The
alternative `OPENAI_API_KEY` process environment takes precedence and
disables saving until you unset it and restart. Never put a key in
the proposal, Lese source, capture files or chat. There is no Team login
requirement. The request sets `store: false`; see the provider's
[data controls](https://developers.openai.com/api/docs/guides/your-data)
for retention. No readback is sent to the provider.

Try [the saved examples](#compare-saved-captures) first. With both files
the card offers `timeline.recorded`; clear B, compare again and it offers
`timeline.gap_b` instead. A [proposal](apps/leserpent-lese/README.md#single-row-proposals)
for the first card cannot authorize a read on the second.
See the [single-provider trial](docs/leserpent-2-roadmap.md#timeline-proposal-trial)
for the actual proposed program and the limits of this result.

### Compare Saved Captures

In a build from this checkout, open **Hub → Compare captures**. Turn off
**Read from connected daemons** for offline comparison. Use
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

### Check Saved Source Records

In a build from this checkout, clear the cutoff and enable **Check saved
source records**. Keep the same files and labels. For A enter revision
`7` and choose [record A](docs/examples/dns-binding-a.json); for B use
`11` and [record B](docs/examples/dns-binding-b.json). Both sides should
report that the record and export agree. The CLI equivalent is:

```sh
./target/lean/leserpent --json evidence compare \
  east/dns@7 docs/examples/dns-saved-a.json \
  west/dns@11 docs/examples/dns-saved-b.json \
  --bindings docs/examples/dns-binding-a.json docs/examples/dns-binding-b.json
```

Change **only** B's expected revision to `12`. Expect exit 3, `gaps` and
`right.binding.status=revision_mismatch`, with A unchanged. Restore `11`
and clear B's record (replace the final path with `-` in the CLI) for
`missing_record`. Neither case falls back to comparing labels alone.

These records are synthetic. A match means the [two recorded reads](docs/leserpent-2-roadmap.md#saved-source-records)
agree with the selection and the exact export bytes. It does not verify a
host or connect to a daemon. Without records, leave the option off and use
the original labels without `@REVISION`.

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

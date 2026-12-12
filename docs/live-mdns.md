# Linux mDNS: Avahi on a private link

Does a probe look different from a normal lookup? Did a reader actually
send a question, or just receive an announcement? Five short one-shot runs
of the formal CLI tested those questions with Avahi 0.8 and a receive-only
socket in another network namespace. See the [redacted Linux result](fixtures/gewyvern_mdns_avahi_linux_x86_64_20261207.json).

| Scope and entry | Independent wire evidence | CLI result |
| --- | --- | --- |
| Publisher startup, `probe` | Three ANY probes proposing the publisher's A record, then an unsolicited announcement. Each probe declared 3 questions and 4 authority records. | `send_probe` and `mdns_probe` on probe evidence, not the announcement. |
| Publisher ordinary lookup, `probe` | A question for a missing lab name, no authority records. | Packet present; no probe stage or IR. |
| Publisher ordinary lookup, `query` | The same kind of A question, without a responder. | `send_query` and `mdns_query`. This does not mean a name resolved. |
| Receive-only peer, `query` | Peer received the startup traffic but never sent a question. | `receive_response` on the announcement; no query IR. |
| Receive-only peer, `response` | Announcement included the test publisher's A record. | `receive_answer` and `mdns_response`. The CLI alone does not tell an announcement from a solicited reply. |

The witness parses the full lab datagrams, including compressed names. CLI
facts are compared by captured prefix (at most 128 bytes), ports and phase
direction. Kernel counters count hook observations, not unique wire packets;
multicast loopback can produce additional observations at the publisher.
IR is an operation label, not a per-packet count. This is single-host IPv4
evidence, not IPv6, an arbitrary mDNS decoder or proof of name ownership.

## Package Comparison

On 2026-12-12 we repeated all five cases with the **extracted DEB**, the
**extracted RPM** and a **workspace build** of Gewyvern 2.8.1. All three
used the same Linux x86_64 host, kernel `7.0.0-48-generic` and Avahi 0.8.
The separate installation checks used disposable containers, not the host's
package manager.

| Input | Installation check | Live capture |
| --- | --- | --- |
| DEB, CLI SHA-256 prefix `f8aadac6` | Ubuntu 24.04, passed | 5/5 |
| RPM, CLI SHA-256 prefix `43caddb4` | Fedora 41, passed | 5/5 |
| Workspace, CLI SHA-256 prefix `4660d4b2` | Not applicable | 5/5 |

All 15 collectors exited with code 0 after SIGTERM, completed final accounting,
reported no loss and left no BPF attachments on their test cgroup. The three
reports agreed with the December 7 workspace baseline on `7.0.0-44-generic`
for every recorded case field, including counts and both negative controls.
Identical counts are an observation, not a requirement for future kernels.
This does not test an installed service, two physical hosts or a public release.

The [redacted comparison](fixtures/gewyvern_mdns_ci108_linux_x86_64_20261212.json)
pins [CI #108](https://github.com/Team-silvortex/gewyvern/actions/runs/47782904878/artifacts/16045432292),
its source commit, ZIP, packages, CLI and DSL hashes, and the modified **test**
harness separately. Only the harness changed for the comparison; neither
packaged CLI was rebuilt. To recover a report, add `cli_origin` (the run key)
and its `cli_sha256` to `common_summary`. The inventory test verifies each
original summary digest, not just the workspace control.

## Reproduce

On an authorized Linux lab host with the [UDP capture prerequisites](live-udp-capture.md),
install Avahi with its system user, iproute2 and util-linux. Build as an
ordinary user:

```sh
cargo test --locked --profile lean -p gewyvern --test production_capture_linux_tdd --no-run
```

Set `TEST_EXE` to the exact executable Cargo printed. Use a new child of a
trusted private directory; keep the path short for the Unix control socket.

```sh
base=$(mktemp -d /tmp/gw-mdns.XXXXXXXX)
sudo GEWY_MDNS_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" --ignored --exact network::mdns::avahi_ipv4 --nocapture
```

The test starts its own unprivileged Avahi with D-Bus disabled, private
mounts for its configuration and runtime socket, and a veth with no host
endpoint. It neither restarts the installed service nor uses host LAN traffic.
Only `summary.json` is intended for sharing; keep raw datagrams, logs and
exports private. The summary includes hashes of the CLI and selected DSL files.

### Check both package payloads

Use the test harness above with protocol files matching the pinned commit.
As an ordinary user, verify the artifact ZIP against the GitHub digest, the
embedded `validation/ci-source-commit.txt` against the intended product commit,
and both package files against their pinned hashes **before** extracting them.
For CI #108 the comparison linked above contains the exact pins. Use a fresh
checkout and copy only the verified `packages/` tree to `target/packages/`,
never the CI validation results. With the two local container images available:

```sh
cargo build --locked --profile lean --bin gewyvern_validate
GEWY_DOCKER_EXECUTION=local ./target/lean/gewyvern_validate --json package-install-smoke
```

Compare the new `target/validation/package-install-smoke/` records with the
archive. Separately, extract the same packages into fresh `deb/` and `rpm/`
directories under a trusted absolute `PAYLOADS` path (use `dpkg-deb -x` and
`rpm2cpio` with `cpio`, without privilege). Each must contain
`usr/bin/gewyvern` and `usr/share/gewyvern/protocols/mdns/`. Set the following
two pins to independently verified **CLI** SHA-256 digests, not archive or
package hashes. Use a fresh private directory on an executable filesystem:

```sh
base=$(mktemp -d /tmp/gw-mdns.XXXXXXXX)
sudo GEWY_MDNS_OUT="$base/run" GEWY_MDNS_PACKAGES="${PAYLOADS:?set PAYLOADS}" \
  GEWY_MDNS_DEB_SHA256="${DEB_CLI_SHA256:?set DEB_CLI_SHA256}" \
  GEWY_MDNS_RPM_SHA256="${RPM_CLI_SHA256:?set RPM_CLI_SHA256}" \
  "${TEST_EXE:?set TEST_EXE}" --ignored --exact network::mdns::packaged_avahi_ipv4 --nocapture
```

The test stages checked copies of each CLI and its three pairs of
`gewy.pkg` and `main.gewy` files. A missing file, version mismatch or
digest mismatch fails that run. Require a successful test exit and **both**
`deb/summary.json` and `rpm/summary.json` under the run directory. Compare
with a separate `avahi_ipv4` control on the same host. Never substitute
a workspace run for a missing package report.

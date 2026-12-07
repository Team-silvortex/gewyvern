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

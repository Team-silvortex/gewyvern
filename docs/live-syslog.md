# Syslog UDP on Linux

Use the [direct UDP collector](live-udp-capture.md) on the **sender's**
cgroup. Choose a non-root cgroup and a private, existing output directory.
Start the observer before the workload emits its logs.

```bash
sudo gewyvern --protocol syslog --entry udp \
  --capture-cgroup /sys/fs/cgroup/system.slice/example.service \
  --capture-udp-port 514 --capture-seconds 30 --json --summary-only \
  --out /var/lib/gewyvern/capture/syslog.json \
  --capture-status /var/lib/gewyvern/capture/syslog-status.json
```

The default template matches outbound UDP to remote port 514. A different
capture port does not rewrite the predicate. There is no request/reply
pairing or inference that a collector accepted, stored or indexed a log.

## Read the result

`syslog_udp_counts` in the JSON summary counts retained observations in this
window, not distinct messages. Repeated datagrams count separately. A
matching full export has one `send_syslog_message` stage per recognized
observation and a single `syslog_udp_message` operation.

- `outbound_datagrams` equals `rfc5424_headers + bsd_headers + unclassified`.
  A priority marker alone is insufficient. The counts describe header shapes,
  not full standards conformance or verified senders.
- `severity_counts` has eight slots, indexed by the low three bits of PRI.
  Only recognized headers contribute.
- `partial_samples` overlaps those totals. A long message can still have a
  recognizable header. If the last sampled byte is a lone structured-data
  dash and the datagram continues, the boundary is unknown. An unclassified
  packet is not necessarily malformed. A partial sample is not packet loss.
- The summary contains no message text or structured-data values in these
  counters. Full JSON retains packet facts with up to 128 payload bytes,
  potentially including actual log content. Keep those files private.
  Check capture status and exit code separately for loss or incomplete runs.

## Reproduce the check

The [Linux evidence](fixtures/gewyvern_syslog_udp_linux_x86_64_20261213.json)
came from two cold boots of an isolated x86_64 guest with no external NIC.
Both emitted the same proof. Each run started the workspace CLI twice,
once for full output and once for summary only. Each pass received eight
datagrams: two from util-linux `logger` over IPv4 and six from one Rust
IPv6 socket. The receivers stayed outside the observed cgroup.

The [test](../tests/production_capture_linux_tdd/syslog.rs) checks each
captured prefix against receiver bytes, including identical consecutive
messages, a long body, a complete 128-byte header, its 129-byte counterexample
and an invalid priority. It verifies clean shutdown, counter reconciliation
and detachment on both passes. This is not a packaged build, a persistent
log service, a throughput test, a TCP/TLS observer or a second physical host.

Use a disposable Linux environment with both loopback families, UDP/514
free, `/usr/bin/logger`, `bpftool` and the [collector prerequisites](live-udp-capture.md).
Build unprivileged and run only the named test with privileges. Use the
executable printed by Cargo and a fresh absolute output path.

```bash
cargo test --locked --profile lean -p gewyvern --test production_capture_linux_tdd --no-run
sudo env GEWY_SYSLOG_OUT=/tmp/gewy-syslog-new-run \
  target/lean/deps/production_capture_linux_tdd-<build-hash> \
  --ignored --exact syslog::udp_logger --nocapture
```

Share only the aggregate `proof.json`, not the private full export.

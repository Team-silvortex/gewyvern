# Observe Core NATS Deliveries

To answer "did the server send a complete message to this subscriber?", start
the observer on Linux **before** opening the subscription. Select the client's
existing non-root cgroup v2 directory, not the broker's. The formal CLI uses
the same BPF privileges, clang and libbpf as the other scoped TCP observers.

```sh
sudo gewyvern capture-nats --capture-cgroup /sys/fs/cgroup/my-subscriber.service \
  --capture-tcp-port 4222 --capture-seconds 15 --json
```

Wait for `capture-nats: ready` on stderr. In a `framed` connection, an event
such as `{"type":"message","payload_bytes":0}` is a **complete empty delivery**.
An empty event list is different: no complete message is asserted. A complete
observation is not an application acknowledgement. No subject, reply subject,
subscription ID, INFO JSON, error text or payload is exported.

The observer follows [Core NATS server framing](https://docs.nats.io/reference/protocols/client#msg):
it checks for a new connection's INFO line, skips message bodies by byte count
and requires the final CRLF. INFO is framing evidence, not JSON validation.
PING, PONG, +OK, -ERR and subsequent INFO lines produce no message events.
If capture stops inside a header, body or terminator, the connection is
`partial_frame`. A bad terminator is `malformed_frame`; HMSG is
`unsupported_type`. An incomplete connection returns no events, even if it
contained a prior complete message. An incomplete report exits 3.

Scope: direct plaintext IPv4 loopback server-to-client traffic. Bounds: 64
connections, 32 messages per connection, 1 MiB per payload, 1024 bytes per
control line and 512 parser steps per segment. Reaching a bound that prevents
parsing is reported as incomplete. No TLS, WebSocket, header-bearing deliveries,
JetStream semantics, request correlation, or installed-service capture claim.
Do not disable TLS to use this command.

The [Linux results](fixtures/gewyvern_nats_cli_linux_x86_64_20261207.json)
cover a real subscriber on NATS 2.15.3, a same-port outside-cgroup control
and split, truncated, malformed, oversized and unsupported framing. To repeat
only this suite, use the [Linux campaign prerequisites](field-validation.md#repeat-the-tcp-peers)
and run the exact test binary with `GEWY_NATS_OUT` set to a new absolute path
and `--ignored --exact nats::production_cli_nats`.

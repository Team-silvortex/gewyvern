# Linux SNMP: reads, timeouts and private exports

For an operator-facing view, use `--protocol snmp --entry get` with
`--json --summary-only` and the [scoped UDP collector](live-udp-capture.md)
on port 161. Use `get-next` or `bulk` for those request types.
**Full JSON is private replay input.** Its packet facts can contain a
recoverable community, object identifier and value, even if none appear
as plain text. Treat raw exports, their copies and peer configuration
as sensitive. Do not attach them to a public issue.

## What the client received

The [redacted December 12 comparison](fixtures/gewyvern_snmp_ci108_linux_x86_64_20261212.json)
used the [CI #108 artifacts](https://github.com/Team-silvortex/gewyvern/actions/runs/47782904878/artifacts/16045432292)
and a workspace build on one Linux x86_64 host. Each product ran with an
isolated read-only Net-SNMP agent, an independent Rust client, and its own
CLI and registry. Seven cases ran twice per product: one full export and
one fresh summary-only capture. A control run preceded the counter change.

| Case | Client and packet evidence | Updated workspace summary |
| --- | --- | --- |
| GET, GETNEXT, GETBULK | Each returned the expected object and value. The bulk request asked for one repetition. | One response per run; no error or exception counts. |
| v1 unknown object | Response with status 2 and error index 1. | One error-status PDU, also counted as `no_such_name_pdus`. |
| v2c unknown object | Status 0 with one `noSuchObject` exception. | One `no_such_object_bindings`, no error-status PDU. |
| Timeout only | A test relay verified and discarded the agent's answer. The client observed one send, no reply. | `no_response` / `request_sent_no_reply`; zero responses. |
| Same-socket recovery | The relay withheld the first answer and passed the next answer unchanged. Two requests with distinct IDs, one received reply, one socket cookie. | Three accepted facts, one response. The recovered window does not diagnose the earlier timeout separately. |

The general `receive_get_response` stage and `primary_failure_mode: none`
do **not** prove that a value was returned. The two original packages lack
`snmp_response_counts`; the comparison records that absence as null. The
[new read counters](book/reference-snmp-read-surface.md) describe observed
responses, not per-request attribution. Stages can be deduplicated.

Full captures were checked against client I/O by direction, cookie, port
and byte digest. Both output modes and status files had mode `0600`.
The test checked the two known fixture markers as text, hexadecimal and
decimal byte lists, and checked for packet byte arrays outside the raw
facts, including in the summary, status, stdout and stderr. This is not a
general redaction guarantee for arbitrary values or other report formats.

## Repeat the comparison

Follow the [verified extraction and build steps](live-mdns.md#check-both-package-payloads).
Use a trusted private parent and the exact Cargo test executable. Have
the Net-SNMP image pinned in the fixture available locally. The test uses
Docker with no external network, no image pull and no published ports.
Only the throwaway agent's loopback listener is configured.

```sh
base=$(mktemp -d /tmp/gw-snmp.XXXXXXXX)
sudo GEWY_SNMP_OUT="$base/run" GEWY_SNMP_PACKAGES="${PAYLOADS:?set PAYLOADS}" \
  GEWY_SNMP_DEB_SHA256="${DEB_CLI_SHA256:?set DEB_CLI_SHA256}" \
  GEWY_SNMP_RPM_SHA256="${RPM_CLI_SHA256:?set RPM_CLI_SHA256}" \
  GEWY_SNMP_PACKAGE_COUNTS=absent \
  "${TEST_EXE:?set TEST_EXE}" --ignored --exact snmp::packaged_cli_snmp --nocapture
```

Use `GEWY_SNMP_PACKAGE_COUNTS=absent` only for the older CI #108 payloads.
Omit it for packages built with the new counters; the test then requires
all three products to emit the expected counts. Require a successful
exit and the top-level `run/summary.json`. This is IPv4 loopback evidence,
not installed-service, SNMPv3, full MIB walk, write or multi-host validation.

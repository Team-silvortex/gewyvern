# Read Saved DNS Evidence

Did the client receive a response? Which facts show it? Does the saved
status describe the same run? Use the native CLI on existing files. This
command does not start a collector, open sockets, contact a resolver, load
runtime configuration or update local state.

## Try It Offline

From the checkout, with the current binary on your path:

```sh
gewyvern evidence dns \
  --udp docs/fixtures/dns-evidence-udp-synthetic.json \
  --tcp docs/fixtures/dns-evidence-tcp-synthetic.json
```

The two files are synthetic. The first is the relevant projection of an
[ordinary capture export](live-udp-capture.md), not a replay bundle. The
[reader tests](../tests/dns_error_runtime_tdd/evidence.rs) also use a full
export built by the runtime. Add `--json` for the same observations as data.

| Observation | Where to check | What it establishes |
| --- | --- | --- |
| One UDP pair, 23 ms, TC set | `udp.examples[0]`: facts `1` and `2` | The response header says truncated. Not a timeout. |
| Two TCP candidates, responses in reverse order | `tcp.examples`: query index 1 maps to response 0; query 0 to response 1 | One response has header RCODE 3. The order of frames is not the pairing key. |
| ID 29713 appears on both transports | `tcp_retry: "not_established"` | Neither matching IDs nor a truncated reply proves TCP retry. Check client logs. |

Now give it the saved status of a **different** run:

```sh
gewyvern evidence dns --json \
  --udp docs/fixtures/dns-evidence-udp-synthetic.json \
  --status docs/fixtures/dns-evidence-status-restart-synthetic.json
```

Expect exit **3**, not a parser failure. `udp.run_id` is still
`synthetic-1` and its pair is still visible. The comparison shows
`status_check.status.run_id` as `synthetic-2`, `same_metadata: false` and
`run_id` among the differing fields. Do not attribute the old observation
to the new process. Even matching metadata is **not** a generation check:
two windows can share cumulative counters, and a file cannot prove liveness.

## Read Your Own Files

Supply at least one of `--udp` and `--tcp`. Inputs must be regular UTF-8
files, not symlinks. Their contents remain unverified local observations.

| Flag | File | Limit |
| --- | --- | --- |
| `--udp` | One UDP/53 `--json --out` export or saved `/v1/latest/export.json` with capture, window facts, rejects, debug counts and trust mode | 64 MiB, 65,536 accepted plus rejected facts |
| `--status` | Optional separate `--capture-status` snapshot for `--udp` only | 64 KiB |
| `--tcp` | [capture-dns-tcp](live-dns-tcp.md) `dns_tcp_frames` v1, bidirectional IPv4 loopback client | 2 MiB, 64 connections per direction, 24 frames per connection per direction |

Status alone, timestamp-only examples, aggregate lab summaries and reason
text are not packet evidence. The reader does not execute embedded programs
or accept precomputed findings as its diagnosis. The two transports can
have different scopes and windows. Neither source fills gaps in the other.

**Keep original files private.** The UDP export can contain DNS names in
its bounded payload prefix. The report omits names, packet bytes, socket
cookies and cgroup paths. It includes run identifiers, message IDs, scope
hashes, times, counts and source positions. A scope hash compares path
strings; it is neither anonymization nor a host identity.

## Interpret The Report

The `--json` output is one `dns_evidence` object, schema version 1. A source
not supplied is `null`; the optional `status_check` appears only when asked.

| Exit | Meaning |
| --- | --- |
| 0 | `observed`: at least one UDP match or TCP candidate and no detected evidence gap. Error replies are observations too. |
| 3 | `gaps` or `no_observations`: read the report on stdout. A missing reply does not prove a timeout. |
| 2 | Invalid options, unreadable file or inconsistent input. With `--json`, read the machine error on stderr, not a partial report. |

Input error codes are `evidence_dns_options_invalid`,
`evidence_dns_read_failed`, `evidence_dns_udp_invalid`,
`evidence_dns_status_invalid` and `evidence_dns_tcp_invalid`.

- **UDP:** Only the client view (remote port 53, local port other than
  53) is paired. A candidate needs a unique query and reply for one
  session, network namespace, socket cookie, IP family, local port and
  message ID. Require direction, opcode 0, a complete header and one
  uncompressed [question](https://www.rfc-editor.org/rfc/rfc1035#section-4.1.2)
  within the 128-byte prefix. Compare label boundaries, ASCII case-insensitive
  name, type and class. Remote addresses are not available for confirmation.
- **Intervals:** Order by timestamp and fact ID. The nearest-rank P50/P95/P99
  use all matched pairs, including zero milliseconds. Only the 32 slowest
  examples are shown. `pairs_with_aggregate_time` counts pairs using a
  normalized UDP segment's shared observation time. These are capture
  intervals, not resolver processing time or on-wire RTT.
- **TCP:** Within each connection use unique IDs and matching type/class.
  The producer does not supply names or per-frame times. Indexes start at
  zero within each direction. A partial direction withholds its frames;
  `not_observed` differs from a framed direction with zero messages.
- **Gaps:** `gaps` counts scoped ID groups, not packets. Reuse or a late
  duplicate invalidates a putative pair for this window. `gap_examples`
  locates up to 32 groups per transport, including the first conflict.
  Also check `unsupported_fact_ids`, `reversed_pairs` and direction outcomes.
  Header counts can include unpaired responses. RCODE is the low four
  header bits only. Non-truncated NOERROR with zero answers is not proof
  of resolution or a particular negative answer.
- **Accounting:** Run totals are cumulative. Window facts are not. A failed,
  unconfirmed drain may preserve a tail newer than its counters; check
  `window_exceeds_retained`. Never add the two counts. Running, failed or
  incomplete capture, rejects and sidecar mismatches qualify the result.
  `analysis_degraded` describes the export's broader analysis, which may
  lack optional fragments. It is not itself a packet loss count.

## Maintaining the pairing rules

[pairing.gewy](../src/evidence/dns/pairing.gewy) defines the offline decisions.
A repeated scoped ID outranks an apparent pair. The same policy counts
message directions and question mismatches for both transports. Only UDP
supplies an observed order. The [adapter](../src/evidence/dns.rs) validates
the product window before handing off facts; status reconciliation and the
decision not to infer retries remain separate from pairing.

Use `cargo dev check evidence dns` to preflight the rules and
`cargo dev test evidence dns` for the [Rust bindings](../src/evidence/dns/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test dns_error_runtime_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.

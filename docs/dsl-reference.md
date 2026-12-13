# DSL Reference Surface

Use this page when you need exact lookup for the stable compatibility and
reference surface of `gewylang`: legacy keys, predicate vocabulary, narrative
ids, fragment parameter schema, and safety boundaries.

This page pairs with:

- [docs/dsl.md](dsl.md)
- [docs/dsl-syntax.md](dsl-syntax.md)
- [docs/book/reference-gewylang-package.md](book/reference-gewylang-package.md)

## Legacy Key Surface

The current preferred `gewylang` surface is the pipeline DSL. The flat
top-level key form remains supported as a compatibility surface for fixtures,
migration work, and older bindings.

Legacy supported keys are:

- `template`
- `window`
- `window.duration_ms`
- `window.lateness_ms`
- `reason`
- `reason_model`
- `reason.rule`
- `fragment`
- `program_model`
- `operation`
- `rule`
- `param`
- `evidence`

### `template`

String template id for the compiled binding.

Example:

```text
template=udp_process_debug
```

### `window`

Currently supported values:

- `default_5s`

The DSL also supports inline window declarations:

```text
window.duration_ms=5000
window.lateness_ms=200
```

When both inline fields are present, `window=` is optional.

### `reason`

Currently supported values:

- `handshake_l1`
- `udp_datagram_l1`

`reason` is still the simplest way to select a built-in reason profile.

### `reason_model`

Optional string id for a declarative reason model.

If omitted while `reason.rule` lines are present, the compiler synthesizes
`<template>_reason_model`.

### `reason.rule`

Declarative reason-rule format:

```text
reason.rule=<predicate>;<key_event>;<narrative>;<dedupe>
```

Optional trailing `module` and `phase` fields are also accepted:

```text
reason.rule=route_resolved;route_changed;route_changed;true;postgres_connect_path;resolve
```

If one or more `reason.rule` lines are present, the DSL compiles them into a
declarative reason model instead of using a built-in reason profile id.

### `fragment`

Adds one fragment to the binding.

Current built-in fragment ids include:

- `tcp_state_fragment`
- `tcp_packet_meta_fragment`
- `udp_packet_meta_fragment`
- `route_meta_fragment`
- `sock_lineage_fragment`

### `program_model`

String id for the compiled program model.

If `program_model` is omitted and you provide `operation` or `rule` lines, the
compiler synthesizes `<template>_dsl_model`.

If `program_model`, `operation`, and `rule` are all omitted, the compiler
falls back to the default program model for the selected `reason` profile.

### `operation`

Program-flow operation id.

Built-in values include:

- `connect_flow`
- `datagram_exchange`
- `unknown`

Custom values are also allowed, for example:

```text
operation=dns_lookup
```

### `rule`

Rule format:

```text
rule=<predicate>;<stage>;<narrative>;<dedupe>
```

Optional trailing fields:

- `module`
- `phase`

`datagram_observed` supports direction and qualifier suffixes such as:

- `local:<port|name>`
- `remote:<port|name>`
- `sport:<port|name>`
- `dport:<port|name>`
- `min_len:<u32>`
- `byte0_mask:<u8>:<u8>`
- `prefix2:<u16>`
- `prefix4:<u32>`
- `byte_at:<offset>:<u8>:<u8>`
- `bytes_at:<offset>:<u8>,<u8>,...`

Example:

```text
rule=datagram_observed:udp:remote:snmp:local_to_remote:byte0_mask:0xff:0x30:byte_at:13:0xff:0xa0;datagram_observed;udp_datagram_sent;true
```

QUIC now has a parallel structured surface:

- `quic_packet_observed:remote:quic:local_to_remote:min_len:1200:long_header:true:type:initial`
- `quic_frame_observed:remote:quic:remote_to_local:type:handshake:frame:crypto`

Supported QUIC qualifiers include:

- `local:<port|name>`
- `remote:<port|name>`
- `sport:<port|name>`
- `dport:<port|name>`
- `min_len:<u32>`
- `long_header:true|false`
- `type:initial|0rtt|handshake|retry`
- `frame:crypto|ack|stream|datagram|connection_close`
- `byte_at:<offset>:<mask>:<value>`
- `bytes_at:<offset>:<byte>,<byte>,...`

### `param`

Fragment parameter binding format:

```text
param=<fragment_id>.<key>=<value>
```

Examples:

```text
param=sock_lineage_fragment.capture_comm=false
param=udp_packet_meta_fragment.min_len=80
```

### `evidence`

Template-local evidence tier override format:

```text
evidence=<fact_kind>:<tier>
```

Examples:

```text
evidence=sock_lineage:core_requirement
evidence=packet_meta:optional_enhancement
```

Accepted fact kinds are:

- `tcp_state`
- `packet_meta`
- `quic_meta`
- `route_decision`
- `sock_lineage`
- `drop_action`
- `attach_scope`

Accepted tiers are exactly `core_requirement` and `optional_enhancement`.

This changes planner classification priority, not the underlying fragment's
kernel behavior.

## Predicates

Current predicate families are:

- `process_bound`
- `socket_state_observed`
- `socket_state_observed:<port>`
- `socket_state_observed:local:<port>[:established]`
- `socket_state_observed:remote:<port>[:established]`
- `route_resolved`
- `datagram_observed:<proto>`
- `packet_observed:<proto>`
- `control_packet_observed:<kind>`
- `routing_packet_observed:<kind>`
- `socks5_frame_observed:<kind>`
- `tunnel_packet_observed:<direction>:<kind>`
- `tcp_message_observed:<kind>`
- `udp_message_observed:<direction>:<kind>`
- `rpc_frame_observed:<service_port|name>:<kind>`
- `graphql_request_observed:remote:<port|name>:<query_get|query_post|mutation_post|subscription_post>:<path>`
- `http_request_observed:remote:<port|name>:<method>:<path>`
- `rtsp_response_observed:remote:<port|name>:<options_ok|describe_ok|setup_ok|play_ok>`
- `snmp_pdu_observed:remote:<port|name>:<get|get_next|get_bulk|response>`
- `ntp_message_observed:remote:<port|name>:<request|response|time_reply>`
- `stun_binding_observed:remote:<port|name>:<request|response|error>`
- `quic_packet_observed:...`
- `quic_frame_observed:...`
- `all(...)`
- `any(...)`

Examples:

```text
process_bound
socket_state_observed:remote:https:established
datagram_observed:udp
packet_observed:tcp:remote:https:local_to_remote
all(process_bound,datagram_observed:udp)
any(route_resolved,socket_state_observed)
```

This vocabulary is shared by both `rule=` program-flow rules and
`reason.rule=` declarative reason rules.

`stun_binding_observed` recognizes modern UDP Binding candidates within a complete,
contiguous 20..128-byte sampled envelope. It checks the exact Binding message type,
magic cookie, declared length, and padded attribute boundaries. `request` is egress;
`response` and `error` are ingress. Success requires a correctly shaped
XOR-MAPPED-ADDRESS (IPv4 or IPv6); error requires an ERROR-CODE with class 3..6
and number 0..99. Only the first occurrence of those attributes is used. Unknown
attributes and padding contents remain opaque. The collector must support offsets
`0..127`; sparse, truncated and oversized samples are not guessed. This does not
validate FINGERPRINT, message integrity, authentication, transaction correlation,
NAT traversal, ICE or TURN. See [RFC 8489](https://www.rfc-editor.org/rfc/rfc8489.html).

`ntp_message_observed` requires a contiguous 48-byte NTPv3/v4 base header
at payload offset zero on UDP. `request` selects egress mode 3; `response`
selects ingress mode 4, including unsynchronised and Kiss-o'-Death candidates.
`time_reply` additionally requires LI other than 3, stratum 1..15, and nonzero
originate/receive/transmit timestamp fields. It still does not establish request
correlation, accurate time, trusted origin or client clock discipline. Leap bits
do not change request intent; v3/v4 are versions, not query versus sync modes.
Required sample offsets are `0..47`; truncated/sparse samples are unsupported.
Extension/MAC bytes are outside this base-header predicate and are not validated
or authenticated. See [RFC 5905](https://www.rfc-editor.org/rfc/rfc5905).

`snmp_pdu_observed` recognizes bounded UDP community-message candidates, not
transaction outcomes. `get`/`get_next`/`get_bulk` require egress; `response`
requires ingress. SNMPv1/v2c use a variable-length BER community field, not a
fixed PDU byte offset; GETBULK requires v2c. The envelope, PDU fields and varbind
shapes must be contiguous and complete within 128 captured bytes. Definite
short and one/two-byte long lengths are supported, including non-minimal BER
lengths; indefinite lengths, gaps, truncation, trailing sampled bytes, larger
messages and v3 are rejected. Required sample offsets are `0..127`, with
unsupported-offset diagnostics for sparse collectors. A generic response can
contain error-status or exception values: it does not prove successful reads,
GET versus GETNEXT versus GETBULK correlation, authorization, or a full walk.
Only the read packages use this predicate; SET/notifications/v3 remain separate
unvalidated breadth work. Protocol shape follows [RFC 3416](https://www.rfc-editor.org/rfc/rfc3416)
and the community envelope in [RFC 1901](https://www.rfc-editor.org/rfc/rfc1901).

`rpc_frame_observed` uses an aligned prefix of up to 512 bytes. Declare
`sample_payload_offsets` as `"0..512"` on the corresponding fragment. The
kind determines direction and whether the service port is local or remote:

- TCP, remote: `grpc_request` and `grpc_send` are outbound; `grpc_receive`,
  `grpc_status`, `otlp_partial` and `otlp_error` are inbound.
- Decoded QUIC, remote: `http3_send_request`, `http3_receive_response` and
  the [HY2 kinds](#https-websocket-and-hy2-observations).
- Decoded QUIC, local: `http3_receive_request`, `http3_send_response`.

For example, `rpc_frame_observed:50051:grpc_receive` checks a complete
HTTP/2 DATA frame containing length-delimited message candidates. It cannot
identify gRPC by itself. The [packaged operations](protocol-capability-map.md#rpc-and-stream-evidence)
also check the preceding evidence, direction, connection and stream. Preserve
repeated frames with `dedupe: false` when counts or stream IDs matter.

`graphql_request_observed:remote:4000:mutation_post:/graphql` reuses the
HTTP/1 request line and path rules below, then checks the operation itself.
Declare `sample_payload_offsets` as `"0..256"`. GET requires a form-encoded
`query` parameter in the line. POST requires a target without a query
string, a single `Content-Length`, `Content-Type: application/json` and the
complete JSON body within 256 bytes. Transfer and content encodings are
unsupported. The top-level `query` must contain a single simple operation;
a nonempty `operationName` must agree. Shorthand selections are queries.
The bounded matcher skips documents with comments, quoted selections,
variable definitions or multiple operations. It does not validate GraphQL
syntax, infer WebSocket subscriptions or establish execution. See the
[query template](../protocols/graphql/query/main.gewy).

`http_request_observed:remote:9200:POST:/*/_search` matches, for example,
`POST /books/_search?q=red HTTP/1.1` followed by CRLF. It requires outbound
TCP, the specified remote port, and a complete HTTP/1.0 or HTTP/1.1 request
line at byte zero in one packet. Declare offsets 0 through 127 in
`tcp_packet_meta_fragment.sample_payload_offsets` (see the
[search template](../protocols/elasticsearch/search/main.gewy)). Missing bytes
before LF or a line longer than 128 bytes including CRLF do not match.

Use uppercase `GET`, `POST`, `PUT`, `DELETE`, `HEAD`, `OPTIONS` or `PATCH`.
Paths start with `/` and have one or more nonempty segments of ASCII letters,
digits, or `-._~`, excluding `.` and `..`. A whole `*` segment matches one such
segment; a final `**` matches one or more. Paths are case sensitive. No URL
decoding, fragment identifiers, absolute URLs or stream reassembly. A query
does not participate in path matching. The predicate stores the pattern, not
the observed target. Raw packet facts can still contain sensitive bytes.

`rtsp_response_observed` is an ingress TCP response candidate, not a dialogue
decoder. It requires a complete RTSP/1.0 `200` header at packet offset zero,
ending within 512 bytes, with a decimal `CSeq`. Header names are case-insensitive
and order-independent; duplicate, folded, malformed or truncated headers are
rejected. It never scans the body or combines packets. Options requires a
`Public` method list, describe requires SDP content type and a positive content
length, setup requires `Session` plus RTP transport, and play requires `Session`
plus `RTP-Info`. Generic `200`, session-only and range-only replies are insufficient.
The predicate declares required payload offsets `0..511`; a sparse collector
reports unsupported offsets rather than claiming live support. A supplied
complete prefix can match a shorter header without requiring body bytes.
This does not correlate requests by CSeq, validate SDP bodies, prove media
delivery, or handle TLS, RTSP/2.0 or TCP stream reassembly.

`packet_observed` supports compact TCP or UDP payload fingerprints. The common
scope qualifiers shared by packet, datagram, and QUIC predicates are:

- `local:<port|name>` or alias `sport:<port|name>`
- `remote:<port|name>` or alias `dport:<port|name>`
- `local_to_remote`
- `remote_to_local`

Its payload qualifier surface includes:

- `local:<port|name>`
- `remote:<port|name>`
- `sport:<port|name>`
- `dport:<port|name>`
- `byte0_mask:<u8>:<u8>`
- `prefix4:<u32>`
- `byte4_mask:<u8>:<u8>`
- `byte13_mask:<u8>:<u8>`
- `byte_at:<offset>:<u8>:<u8>`
- `bytes_at:<offset>:<u8>,<u8>,...`

`quic_frame_observed` requires `frame:<type>` and accepts scope qualifiers,
`type:<packet-type>`, `byte_at`, and `bytes_at`. Use compiler findings rather
than guessing unsupported packet or frame names.

### RDP, SMB and S3 Observations

Use `tcp_message_observed:<kind>` with the indicated
`tcp_packet_meta_fragment.sample_payload_offsets`. Keep packet stages
non-deduplicating. A [qualified operation](protocol-capability-map.md#rdp-smb-and-s3-evidence)
requires ordered evidence on one client socket, not just a stage or port.

| Entry | Outbound kind | Inbound kind | Sample |
| --- | --- | --- | --- |
| RDP connect | `rdp_request` | `rdp_confirm` | `0..19` |
| RDP denied | `rdp_request` | `rdp_disconnect` or `rdp_failure` | `0..19` |
| RDP channel | `rdp_send_channel` | `rdp_receive_channel` | `0..19` |
| SMB negotiate | `smb_send_negotiate` | `smb_receive_negotiate` | `0..70` |
| SMB session | `smb_send_session_setup` | `smb_receive_session_setup` | `0..70` |
| SMB tree | `smb_send_tree_connect` | `smb_receive_tree_connect` | `0..70` |
| S3 list-buckets | `s3_list_buckets` | `s3_response` | `0..512` |
| S3 get/head/put/delete-object | `s3_get_object`, `s3_head_object`, `s3_put_object`, `s3_delete_object` | `s3_response` | `0..512` |

**RDP, TCP/3389.** Match the TPKT length, X.224 length indicator and client
reference of an aligned [request](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/e78db616-689f-4b8a-8a99-525f7a433ee2)
and its first reply. Accept an 11-byte header or one additional eight-byte
negotiation structure. A failure inside a [confirm](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/13757f8f-66db-4273-9d2c-385c33b1e483)
is not a normal confirm. A later disconnect cannot undo a prior confirm.
[Channel data](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/d5624241-aa4d-465a-b66d-698b19d0d826)
checks the unsegmented Send Data length and channel ID in each direction.
No cookies, routing tokens, desktop activity or credential decisions.

**SMB, TCP/445.** Require [Direct TCP framing](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/1dfacde4-b5c7-4494-8a14-a09d3ab4cc83)
and a [synchronous SMB2 header](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/fb188936-5050-48d3-b350-dc43059638a4).
Check direction, command, structure sizes and the full 64-bit MessageId.
Only zero-status responses qualify. No compound, asynchronous, encrypted
or intermediate authentication exchanges. Variable fields are not decoded.

**S3, TCP/80.** Require a single HTTP/1.1 Host matching
[service or virtual-hosted addressing](https://docs.aws.amazon.com/AmazonS3/latest/userguide/VirtualHosting.html)
on `s3[.<region>].amazonaws.com`, optionally with a bucket prefix and port 80.
Only a [service-root GET](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListBuckets.html)
matches list-buckets. Objects need a bucket and nonempty key. Require a
complete header within 512 bytes, a single aligned request and a final
HTTP/1.1 status (200 through 599). Isolated informational replies other
than a protocol switch leave the request pending. Omit queries, copy requests, chunked
or split uploads, pipelining and custom endpoints. Do not interpret an
exchange as success. Use synthetic inputs; raw packet samples may include
header values or body bytes.

### Kerberos and RADIUS Observations

Use `udp_message_observed:<direction>:<kind>` with
`udp_packet_meta_fragment.sample_payload_offsets` set to `"0..512"`.
Use the same kind for `local_to_remote` requests and `remote_to_local`
responses. Keep both stages non-deduplicating. The
[offline fixtures](protocol-capability-map.md#kerberos-and-radius-evidence)
contain only placeholders. Do not supply real identity or credential data.

| Kind | Outbound | Inbound |
| --- | --- | --- |
| `kerberos_as` | AS-REQ | AS-REP |
| `kerberos_tgs` | TGS-REQ | TGS-REP |
| `kerberos_as_error` | AS-REQ | KRB-ERROR |
| `radius_access` | Access-Request | Access-Accept |
| `radius_denied` | Access-Request | Access-Reject |
| `radius_challenge` | Access-Request | Access-Challenge |

[Kerberos V5](https://www.rfc-editor.org/rfc/rfc4120.html#section-5)
uses remote UDP/88. Require one fully sampled message with definite,
minimal DER lengths, an application tag and SEQUENCE, version 5, consistent
message type and ordered, explicitly wrapped fields. Nested values are
opaque. AS and TGS share one pending slot because there is no common
cleartext transaction key for these replies and errors. An observed
[KRB-ERROR](https://www.rfc-editor.org/rfc/rfc4120.html#section-3.1.3)
can be part of a continuing exchange. It does not establish denial.

[RADIUS](https://www.rfc-editor.org/rfc/rfc2865.html#section-3) uses remote
UDP/1812. Require the full declared message within the sample (20 to 512
bytes here, not the full protocol maximum of 4096). Ignore UDP padding
outside that length. Walk attribute boundaries with nonzero types and
lengths of at least three bytes. Do not interpret the values. Distinct
Identifiers can be pending concurrently. Any matching Accept, Reject or
Challenge retires that request, including in the other entry views.

A pair requires ordered retained facts on one transport, session, network
namespace, nonzero socket cookie, IP family and port pair. The pending set
is bounded at 64 keys. Reusing an outstanding key leaves that key ambiguous
for the rest of the window. A matching reply stage may still be visible.
The observations do not bind peer IP, detect delayed duplicates after a
completed exchange, validate authenticators or prove application access.

### HTTPS, WebSocket and HY2 Observations

Use [offline inputs](protocol-capability-map.md#https-websocket-and-hy2-evidence).
TCP offsets start at an aligned payload with plain IPv4/IPv6 and a 20-byte
TCP header. These paths do not reassemble segments.

- `tcp_message_observed:https_hello` uses `"0..512"`. Require one complete
  outbound [ClientHello](https://www.rfc-editor.org/rfc/rfc8446.html#section-4.1.2)
  on TCP/443: record and handshake lengths, legacy version 3.3, bounded
  session ID, cipher suite and compression vectors, and one well-framed
  [ALPN](https://www.rfc-editor.org/rfc/rfc7301.html#section-3.1) extension
  offering `h2` or `http/1.1`. An offer is not proof of negotiation.
- [WebSocket upgrade](https://www.rfc-editor.org/rfc/rfc6455.html#section-4)
  uses `tcp_message_observed:ws_upgrade` and `tcp_message_observed:ws_switch`
  with `"0..512"` on TCP/80. Require complete, separately aligned HTTP/1.1
  headers: GET with Host, version 13 and a 16-byte decoded key, then 101.
  Both need Connection and Upgrade tokens. The response accept value must
  match the request challenge on the same client socket and ports. An
  unmatched response may remain a stage, not a completed upgrade.
- [WebSocket frames](https://www.rfc-editor.org/rfc/rfc6455.html#section-5)
  use `"0..8"` and the same predicate with `ws_send_text`, `ws_receive_text`,
  `ws_send_binary`, `ws_receive_binary`, `ws_send_close` or `ws_receive_close`.
  Require a single final, unextended frame, a client mask key only on
  egress, a minimal length encoding and an exact wire length. Close bodies
  are empty or 2 to 125 bytes. No body, UTF-8 or close code validation.
  These independent header candidates do not assert an earlier upgrade.

[HY2](https://v2.hysteria.network/docs/developers/Protocol/) uses
`rpc_frame_observed:hy2:<kind>` with `"0..512"` on remote UDP/443.
The inputs are **decoded, redacted synthetic QUIC facts**, not ciphertext.
Use short-header metadata and one aligned length-bearing frame. No
credentials, private headers or actual forwarding are needed.

| Kind | Required evidence |
| --- | --- |
| `hy2_auth_request`, `hy2_auth_response` | Offset-zero client bidirectional STREAM, HTTP/3 HEADERS, static [QPACK](https://www.rfc-editor.org/rfc/rfc9204.html#appendix-A) projection of POST, https, authority hysteria and path /auth. The response uses literal status 233 and a literal hysteria-udp boolean on that stream. |
| `hy2_tcp_request`, `hy2_tcp_response` | After that exchange, a different client stream carrying a length-checked TCP request header and a matching status-zero reply header. No successful data transfer inferred. |
| `hy2_udp_send`, `hy2_udp_receive` | Require UDP enabled and two oppositely directed length-bearing [DATAGRAM](https://www.rfc-editor.org/rfc/rfc9221.html#section-4) frames with unfragmented message headers and one session ID. Packet IDs need not match. This is session activity, not a per-packet acknowledgment. |

Require one retained socket, namespace, session and port pair, monotonic
times, one authentication exchange and at most 64 pending relay keys.
Close variants also require a subsequent peer CONNECTION_CLOSE. Initial,
CRYPTO, generic STREAM and DATAGRAM metadata alone do not qualify. This
subset excludes dynamic or Huffman-coded fields, fragmentation, stream
reassembly, identity validation and decryption.

### IMAP, SIP and Syslog Observations

These predicates classify prepared, aligned client-side packet facts. For
TCP use `tcp_message_observed:<kind>` with the direction fixed by the kind.
Assume plain IPv4 or IPv6 and a 20-byte TCP header. There is no stream
reassembly. For UDP use `udp_message_observed:<direction>:<kind>`.
Offset ranges below are end-exclusive, relative to the transport payload.

- [IMAP](https://www.rfc-editor.org/rfc/rfc9051.html#section-2.2)
  on TCP/143 uses `"0..24"`. Inbound `imap_banner` looks for an untagged
  OK greeting. Outbound `imap_login` and `imap_select` require a tag,
  command word, space and room for arguments. Commands and statuses
  ignore ASCII case. Tags are case-sensitive, 1 to 16 ASCII letters,
  digits, dots, underscores or hyphens. Inbound `imap_login_ok`,
  `imap_login_no` and `imap_select_ok` use the latest matching tag in
  up to 64 earlier retained facts on the same socket and ports. Another
  command or completion with that tag supersedes the earlier command.
  Keep stages non-deduplicating. No argument parsing or complete line
  validation. Use synthetic prefixes only; samples can include private data.
- [SIP](https://www.rfc-editor.org/rfc/rfc3261.html#section-17.1.3)
  on UDP/5060 uses `"0..512"`. Use `sip_register`, `sip_invite` or
  `sip_bye` for both `local_to_remote` and `remote_to_local`. Require
  a SIP/2.0 start line and complete CRLF header block with top UDP Via
  branch, From, To, Call-ID and CSeq. Check Content-Length if present.
  This subset pairs a request with a later 200 by socket, top branch,
  method, Call-ID and sequence number. An unmatched 200 can appear as
  a stage but cannot qualify the exchange. Inbound `sip_response`
  (100 to 699), `sip_4xx`, `sip_5xx` and `sip_6xx` are independent
  observations. No folded headers, bodies, dialogs or media interpretation.
- Syslog `local_to_remote:syslog_udp` on UDP/514 and `syslog_tcp` on
  TCP/514 use `"0..512"`. Require PRI 0 to 191 and a recognizable
  [version 1](https://www.rfc-editor.org/rfc/rfc5424.html#section-6) or
  [BSD](https://www.rfc-editor.org/rfc/rfc3164.html#section-4.1) header.
  The [live UDP producer](live-syslog.md) supplies at most 128 bytes.
  Keep the UDP packet and reason rules non-deduplicating so repeated
  sends on the same socket remain separate observations.
  [TCP framing](https://www.rfc-editor.org/rfc/rfc6587.html#section-3.4)
  requires a single frame with the exact declared octet count or a
  fully visible LF or CRLF terminator. No structured-data value decoding.
  The separate `syslog_tls` kind on [TCP/6514](https://www.rfc-editor.org/rfc/rfc5425.html)
  uses `"0..11"` for a [ClientHello](https://www.rfc-editor.org/rfc/rfc8446.html#section-4.1.2)
  header with compatible record and handshake lengths. This is only a
  transport candidate, not a verified handshake or a log message.

### Completion Policies

[Sequence, transaction and branch steps](gewylang-llm-guide.md#completion-policies)
are optional program constraints. Programs without them retain the host's
existing protocol requirements. They are not new capture capabilities.

| Declaration | Current use | Required evidence |
| --- | --- | --- |
| `sequence :flow` | Additional flow constraint | Ordered retained stages; not a clock, key or socket guarantee. |
| `sequence :socket` | IMAP auth, denial and select | Ordered packet observations on one session, namespace, nonzero socket cookie, IP family and port pair. IMAP also checks the typed messages in order. |
| `branch :flow` | [SIP denied](../protocols/sip/denied/main.gewy) | First path supported by retained stages in fact order; optional route context. |
| `branch :socket` | [WebSocket close](../protocols/websocket/close/main.gewy) | Packet or datagram stages on the same socket with nondecreasing timestamps. |
| `transaction :coalesce` | CoAP, SSDP discovery and SIP requests | Equal transaction key and compatible reply; the stricter `:ambiguous` is also available. |
| `transaction :ambiguous` | TFTP, Kerberos and RADIUS | Never merge overlapping requests. An attempted upgrade to `:coalesce` is a compile error. |

Transactions retain at most 64 concurrent keys per window and flow, including
quarantined keys. A retry of a tracked key does not itself exceed capacity.
Choose what happens on the first **new** key beyond the limit:

| Keyword after the retry policy | Result for this flow in this window |
| --- | --- |
| `overflow: :stop` (default) | Stop matching. Keep earlier completions; do not classify unresolved requests as timeouts. |
| `overflow: :drain_known` | Refuse new keys, including reuse of freed slots. Keep processing retries and compatible replies for keys still held. |

For example, `|> transaction :coalesce, overflow: :drain_known` is the
shipped CoAP policy. Both choices preserve observations and mark timed
results [truncated](export-format.md#program_timing) on overflow.
A reply earlier than its request cannot complete it. The host still validates
protocol-specific keys and can consume a matching but unselected result.
There is no cross-window carry, retransmission timer or implicit success.
One-way events such as Syslog UDP do not accept a transaction declaration.

#### Transaction Keys

After `transaction`, use one `key` step with 1..4 distinct fields. The
fields form a tuple; order in the source does not matter. Both sides must
match every component on the same session, network namespace, nonzero
socket cookie and IP family. Omitting `key` selects the operation's minimum
fields below. An explicit key must include them all.

| Operation | Minimum declaration |
| --- | --- |
| CoAP GET, POST, PUT, DELETE | `key :local_port, :coap_message_id, :coap_token` |
| SIP REGISTER, INVITE, BYE | `key :local_port, :sip_branch, :sip_call_id, :sip_cseq` |
| SSDP discovery | `key :local_port, :ssdp_target` |
| RADIUS access, challenge, denied | `key :local_port, :radius_identifier` |
| TFTP read, write, error; Kerberos AS, TGS, AS error | `key :local_port` |

You may add `:remote_port` if there is room. For example, changing the
[TFTP read program](../protocols/tftp/read/main.gewy) to
`key :local_port, :remote_port` leaves both stages visible but excludes
replies from a different server port. This stricter condition is **not**
the shipped default: TFTP normally changes server port.

An empty CoAP token is a value distinct from a zero byte or a missing field.
SIP uses the parsed branch, Call-ID and numeric CSeq; the operation fixes
the method. SSDP still handles `ssdp:all` through its adapter. Kerberos
still checks compatible message kinds and RADIUS still consumes unselected
outcomes. No field can override those checks or change retry policy.
Opaque values are equality-only: they do not become branch registers, new
capture fields or exported key values. Existing sampled facts are unchanged.

To inspect the canonical key and run an offline example, try
`gewyc ir protocols/tftp/read/main.gewy --json` and
`gewyvern --protocol tftp --entry read --json`. All 17 entries above
have synthetic request/reply observations. The examples exercise matching,
not live traffic, authentication or server behavior.

#### Transaction Replies

A reply can retire a request without proving the result selected by this
entry. For example, [RADIUS access](../protocols/radius/access/main.gewy)
uses these steps:

```gewy
|> transaction :ambiguous
|> key :local_port, :radius_identifier
|> timing timeout_ms: 1000
|> reply :access_request, :access_accept, :complete
|> reply :access_request, :access_reject, :consume
|> reply :access_request, :access_challenge, :consume
|> follow :access_request, :access_challenge, :access_request, :radius_state, timeout_ms: 3000, max_rounds: 4
```

The first compatible reply for an unambiguous pending key consumes it.
`:complete` also qualifies the result if the corresponding send and receive
stages were observed. `:consume` only retires the request. A Challenge
therefore prevents a later Accept from completing the same request.
A fresh request can reuse that identifier. A reply for a different key,
an incompatible message type or a reply timestamped before the request
cannot retire it. The rules do not filter observed stages or send traffic.

The six supported entries use the following vocabularies:

| Request | Compatible replies | Entry eligible for `:complete`, in the same order |
| --- | --- | --- |
| `access_request` | `access_accept`, `access_reject`, `access_challenge` | RADIUS `access`, `denied`, `challenge` |
| `as_request` | `as_reply`, `error` | Kerberos `as`, `as-error` |
| `tgs_request` | `tgs_reply`, `error` | Kerberos `tgs`, none |

Omitting all rules keeps the adapter's default selection. With explicit
rules, declare **all three RADIUS pairs or all four Kerberos pairs** once
each, including those not displayed in this entry. In particular, a TGS
error retires a pending TGS request, not an AS request. An eligible pair
can be restricted to `:consume`; a different pair cannot be promoted to
`:complete`. These outcomes describe observed envelopes, not proof of
authentication or authorization.

With `timing`, every compatible pair has a separate clock distribution,
including `:consume` outcomes. For example, replace the Reject rule above
with `|> reply :access_request, :access_reject, :consume, timeout_ms: 250`.
A 300 ms Reject now counts as a late Reject, not a completed Access or
a missing response. Without a reply, the same request is still pending at
300 ms: there is no basis for guessing which result will arrive.

The optional `timeout_ms` keyword is a positive `u64` no greater than the
program's `timing` threshold. Without an override, the pair inherits that
threshold. Omitting `timing` disables measurement and forbids overrides.
Inspect [reply statistics](export-format.md#reply-statistics) with
`gewyvern --protocol radius --entry access --summary-only --json`.
The offline demo answers three identifiers in reverse order (Accept 10 ms,
Reject 30 ms, Challenge 50 ms), then adds another Challenge and an Accept
at 10 ms each. Switch to `--entry denied` or `--entry challenge`: only the
selected pair changes, not the samples. These are synthetic timestamps.

#### Following Transactions

After all explicit `reply` rules, one optional `follow` takes four atoms:
the source request, its reply, the next request and a host-projected marker.
Declare `timing` in the same program. The source may be `:consume` or
`:complete`. This adds evidence to [reply statistics](export-format.md#reply-statistics);
it does not change the selected result, wait threshold, or single-round key.

The three RADIUS views support the rule above. Within each round, the
request and reply must match by Identifier. Between rounds require a **new**
Identifier and the same single, nonempty, opaque
[State](https://www.rfc-editor.org/rfc/rfc2865.html#section-5.24) on a
matched Challenge and a later Access-Request. Compare exact bytes, including
leading zeroes, in one retained transport, session, namespace, socket, IP
family and port pair. Peer IP is not established by these facts. Order,
proximity, and a shared socket alone never establish a link.

Only count a link once the successor has its own unambiguous reply. Missing
or duplicate attributes supply no marker. Competing uses of a marker in
the same scope invalidate that link even if a later conflict arrives after
the first successor's reply. There is no cross-window state. A missing
link does not prove that the conversation ended. No Kerberos continuation
marker is exposed by the current envelope checks.

No extra step is needed for [chain timing](export-format.md#chain-statistics).
A matched Challenge followed by another matched Challenge and an Accept
contributes two gaps but just one end-to-end Accept duration. A request
carrying a marker whose origin is outside the retained window can still
start a measurable suffix, not a complete chain. These measurements do
not alter single-round timeout or result selection.

#### Chain Limits

Two optional `u64` keywords on `follow` set independent observation
limits. Use either, both or neither. Neither is a protocol default.

- `timeout_ms` is a positive duration no longer than the observation
  window. It runs from the **first request**, without resetting on replies
  or subsequent requests. It may be longer or shorter than the per-round
  `timing` value. Exactly on the deadline is still on time.
- `max_rounds` is 2..64 including the first request. The first unambiguous
  start beyond the bound counts once, even before its reply. This does not
  discard later observations, prevent a final result or change the 64-marker
  storage limit.

Run the [strict example](examples/radius-chain-limits.gewy):

```sh
gewyvern --dsl docs/examples/radius-chain-limits.gewy --summary-only --json
```

It uses the same 90 ms demo with a 75 ms deadline and a two-round limit.
At 75 ms the second reply has arrived, but request 3 has not. The eventual
Accept is late, attributed to round 3 `await_request`. Moving the deadline
to 80 ms, exactly when request 3 arrives, gives `await_reply` instead.
See [chain policy counters](export-format.md#chain-policy).

#### Chain Assertions

After a timed `follow`, optionally declare what would satisfy the observer.
These checks apply **per complete, anchored chain**, including final replies
marked `consume`. They do not select results, stop processing, impose a deadline
or change the CLI exit status. Omit them to keep the original report.

```gewy
|> assert :terminal, :access_accept, :access_reject
|> assert :path, :access_challenge, :access_reject
|> assert :path, :access_challenge, :access_challenge, :access_accept
|> assert :latency, total_ms: 90, wait_ms: 20, gap_ms: 10
```

- `terminal` lists 1..16 distinct final replies to the successor request.
  The continuation pair itself cannot end the chain.
- Each `path` is an exact sequence of **reply names**, including the first
  continuation and the last reply. Declare up to 16 alternatives. Any one
  suffices; this is not a coverage requirement. A two-round Accept above
  fails the path check even though its terminal is allowed. Only a follow
  back to the same request can have more than two rounds. At most 64 links
  can be confirmed, so a path can name 2..65 replies.
- `latency` accepts any nonempty subset of `total_ms` (first request to
  final reply), `wait_ms` (sum of gaps) and `gap_ms` (longest single gap).
  Each gap runs from a continuation reply to its successor request.
  Use positive integer milliseconds within the observation window. Equality
  passes; comparisons use the event clock, not rounded percentiles.

Use at most one terminal list and one latency declaration. All configured
categories must hold. A known violation wins over missing evidence; without
one, incomplete evidence gives `unknown`, not success. See
[assertion results](export-format.md#chain-assertions).

Run the [offline example](examples/radius-chain-assertions.gewy):

```sh
gewyvern --dsl docs/examples/radius-chain-assertions.gewy --summary-only --json
```

Its three-round Accept meets all three budgets exactly. Reducing `gap_ms`
to 9 fails one chain, not two, even though both gaps exceed the budget.

#### Conditional Paths

`branch` is a completion policy, not an action or a value expression.
Declare 2..32 `when` paths (1..32 with `repeat`, `compare` or `partition`). The first argument is a unique terminal name;
the remaining arguments name phases in observation order. Use at most 64
distinct phases, each with exactly one emitting program rule in the same
module. Names use 1..128 ASCII letters, digits, underscores, dots or hyphens.
Paths can share prefixes but cannot repeat phases, rejoin, or end at a
prefix of another path. `optional` applies to a named non-leaf everywhere.

A fact can advance only one step. Only optional ancestors or zero-minimum blocks can be skipped.
Unrelated stages do not advance the path. Once a path diverges, its sibling
cannot finish it. By default the first leaf wins for that flow in the current window.
If one fact offers multiple eligible steps, or the key limit is exceeded,
no terminal is selected. There is no declaration-order fallback.
[Exported outcomes](export-format.md#program_flows) do not assert causality.
Optional `timing` measures the selected path without changing that decision.

#### Partitioned Branches

Use [partition](examples/coap-partition.gewy) when several requests can
overlap on one socket. Unlike a comparison on the current path, the key
selects an independent path **before** testing its field guards:

```text
|> branch :socket
|> partition :coap_message_id
|> when :answered, :send_request, :receive_response
|> timing timeout_ms: 1000
```

- One `partition` adds 1..4 distinct [fields](#field-guards) to the socket
  key. Their declaration order is immaterial. Each must be available on
  every path phase, with `dedupe: false`. Missing key data skips the fact.
- All paths share one required, non-repeating start and have at least one
  later stage. Each key owns its registers, trace and original start time.
  An orphan reply does not start a path. A new start after completion is
  permitted; a second start while pending quarantines this key for the
  remaining window, even for a possible retransmission. Use `transaction`
  instead for protocol-specific retry coalescing.
- One flow admits at most 64 paths per retained window, counting completed,
  pending, rejected and ambiguous paths. On overflow no new path starts;
  admitted paths can finish. There is no eviction or cross-window carry.
- [Results](export-format.md#program_flows) describe observed paths, not
  protocol success. For CoAP the two stages must still pass the full
  host exchange check within the same outcome to qualify the operation.
  Message ID reuse alone does not establish which request a reply answers.

#### Field Guards

After `branch`, use `bind :request, :packet_len, :size` to remember a
field from an accepted stage. Then `compare :reply, :packet_len, :gt, :size`
requires **current field > bound value**. Operators are `eq`, `ne`, `lt`,
`le`, `gt` and `ge`. All comparisons on a phase must pass. Both phases
must emit packet or datagram observations with `dedupe: false`.

| Field | Gewyvern projection | Comparable with |
| --- | --- | --- |
| `local_port`, `remote_port` | Local or remote endpoint port, if present | Either port |
| `packet_len` | Observed total packet length (`tot_len`), not payload size | Packet length |
| `coap_message_id` | Message ID on a typed CoAP UDP observation | CoAP Message ID |

Each branch allows up to 8 uniquely named, used variables and 16 comparisons.
Do not repeat a (phase, field, variable) comparison. On every path containing
a read, the writer must be a required earlier phase. A binding inside a
`repeat` is rewritten each round and can only be read later in that round.
Values are local to the matching flow or socket cursor, not global.

A missing field never means zero, even for `ne`. A missing value or failed
comparison skips the candidate without changing bindings or restarting the
clock. If several eligible transitions remain on one fact, do not choose by
declaration order. Only an unambiguous transition commits its writes.
The original observations remain visible.

The [CoAP example](examples/coap-message-id.gewy) selects one path per
program flow. It is not a table of outstanding transactions. The host still
checks the full exchange key for protocol evidence on the selected stages.

#### Bounded Repeats

After `branch`, declare `repeat :request, :page, min: 1, max: 3` and write
the body **once** in each applicable path, e.g.
`when :done, :request, :page, :finish`. This accepts one to three complete
request/page pairs followed by finish. A repeat is passive: it does not
send requests, infer a reply key, retry, or reset the timer.

- Bounds are inclusive and required. `min: 0` permits skipping a whole block.
  Use `min: 2, max: 2` for exactly two rounds. The terminal must be outside
  the block. Disjoint blocks can follow each other; no nesting, overlap,
  optional members, or exits midway through a round. Use `dedupe: false`
  for stages that can repeat.
- Each observation phase has one state per possible round. Across the entire
  plan, distinct phase count plus the sum of `width * (max - 1)` must fit
  64 states. Shared prefixes count once. The start state consumes no fact.
- Unrelated observations do not advance the machine. An out-of-order block
  member, premature exit or excess round rejects that key for this window.
  The key still occupies one of the 64 tracking slots. Other keys can finish
  independently. A single fact offering conflicting transitions remains
  ambiguous. Counts and stage indices survive [replay](export-format.md#program_flows).

See the [WebSocket frame-order example](examples/websocket-rounds.gewy).
It is a sample constraint, not a rule imposed on normal WebSocket traffic.

### Event-time Measurement

Use `|> timing timeout_ms: 1000` once with a sequence, a branch, a direct
CoAP, TFTP or SIP request transaction, or a [multi-result transaction](#transaction-replies)
for Kerberos or RADIUS. The example threshold is an author
choice, not a protocol timeout. See the shipped [CoAP GET](../protocols/coap/get/main.gewy),
[POST](../protocols/coap/post/main.gewy), [PUT](../protocols/coap/put/main.gewy),
[DELETE](../protocols/coap/delete/main.gewy),
[TFTP read](../protocols/tftp/read/main.gewy), [SIP register](../protocols/sip/register/main.gewy)
and [IMAP select](../protocols/imap/select/main.gewy) programs. SSDP wildcard
responses do not support transaction timing; the compiler rejects that
combination instead of guessing a pair.

For a [timed branch](../protocols/sip/denied/main.gewy), one timeout
threshold applies from the first **observed** phase, not from the last
transition. Each terminal has separate totals and distributions per observed
edge. Skipping an optional stage measures the direct gap. At a missed
deadline the last phase observed by that deadline determines the candidate
terminals. Do not attribute a shared wait to all candidates. A late
completion replaces the outstanding wait in a new snapshot.
[Branch statistics](export-format.md#branch-statistics) describe the counters.

The observation window retains both endpoints of
`[end - duration_ms, end + lateness_ms]`. Timeout age is measured to `end`,
not the admission cutoff or the machine's current time. A request exactly
at the deadline is still pending. A reply exactly at the deadline is on
time. Thresholds do not suppress an otherwise qualified protocol result.
See [the export contract](export-format.md#program_timing) for counters.

### UDP Message Observations

`udp_message_observed:local_to_remote:coap_get` checks one prepared
outbound UDP payload. Use `remote_to_local` for the corresponding inbound
frame. Both rules use the same kind. Offset zero starts after the UDP
header. Use plain IPv4/IPv6 or normalized UDP segment metadata. Set
`udp_packet_meta_fragment.sample_payload_offsets` as follows:

| Kind | End-exclusive range | Supported framing |
| --- | --- | --- |
| `coap_get`, `coap_post`, `coap_put`, `coap_delete` | `"0..128"` | [CoAP v1](https://www.rfc-editor.org/rfc/rfc7252) on remote 5683. CON request and piggybacked ACK with Content, Created, Changed or Deleted respectively. Zero to eight token bytes. Walk option delta/length extensions. A payload marker requires at least one following wire byte. |
| `ssdp_discovery` | `"0..512"` | [UPnP Device Architecture 1.1, section 1](https://openconnectivity.org/upnp-specs/UPnP-arch-DeviceArchitecture-v1.1.pdf). Remote 1900. M-SEARCH with multicast HOST, quoted discovery MAN, positive MX and ST. A 200 response needs a specific ST and matching USN. An exact target or the search target `ssdp:all` qualifies. |
| `ssdp_notify` | `"0..512"` | Outbound NOTIFY on remote 1900 with multicast HOST, specific NT, compatible USN and NTS `ssdp:alive` or `ssdp:byebye`. One direction only. |
| `tftp_read`, `tftp_write`, `tftp_error` | `"0..128"` | [Base TFTP](https://www.rfc-editor.org/rfc/rfc1350) to remote 69. Nonempty filename and terminated octet or netascii mode, no options. RRQ pairs with DATA 1 (0 to 512 data bytes) or a terminated ERROR (code 0 to 7); WRQ pairs with an exact four-byte ACK 0. |

Use [observe](gewylang-llm-guide.md#rule-calls) or separate rules. The
compiled program's directional predicates, not the spelling of the phases,
select the roles for CoAP, SSDP discovery, TFTP, SIP request exchanges,
Kerberos and RADIUS. Use exactly one `datagram_observed` signal for each
direction of the selected kind, with distinct nonempty phases in one module.
Do not reuse either phase on another emitting rule: a stage alone cannot
distinguish their origins. Missing or ambiguous roles leave individual stages
visible but cannot qualify the exchange. Syslog UDP and SSDP NOTIFY need
only the send role; SIP response needs only the receive role.

Keep both directions non-deduplicating. The paired entries require the
request before its reply in one transport flow with matching session,
namespace, nonzero socket cookie, IP family and local port. The pending
set is bounded at 64 distinct keys. CoAP matches Message ID and token,
not just the response code. TFTP permits a different nonzero response
port, but repeated outstanding requests on one key are ambiguous.

SSDP requires a complete CRLF-terminated header block. The supported
HOST values are `239.255.255.250:1900` and `[FF02::C]:1900` for their
respective IP families. Header names are case insensitive. Duplicate
identifying fields fail the check. A matching HOST string is not proof
of the actual destination address. These are [offline examples](protocol-capability-map.md#udp-message-evidence),
not instructions to contact devices.

### Tunnel Packet Observations

Use `tunnel_packet_observed:remote_to_local:geneve_options` for an inbound
Geneve data message with options. The direction is `local_to_remote` or
`remote_to_local`. UDP destination ports are remote on egress and local
on ingress. Use `tcp_packet_meta_fragment.sample_payload_offsets` for
`pptp_control` and `udp_packet_meta_fragment.sample_payload_offsets` for
the others. Offset zero starts at the TCP/UDP payload or directly at
the native GRE, ESP or AH header. The latter three have no ports.

| Kind | Range (end excluded) | Evidence in a single packet |
| --- | --- | --- |
| `ipsec_esp` | `"0..8"` | Native [ESP](https://www.rfc-editor.org/rfc/rfc4303), protocol 50. Fixed SPI and sequence, at least 12 bytes on wire, four-byte alignment. |
| `ipsec_ah` | `"0..12"` | Native [AH](https://www.rfc-editor.org/rfc/rfc4302), protocol 51. Zero reserved field, header size (Payload Len + 2) times four, at least 16 bytes, fits the packet and aligned to eight for IPv6. |
| `wireguard_handshake` | `"0..12"` | Remote UDP/51820. Outbound 148-byte type 1 and inbound 92-byte type 2. Response receiver index at offset 8. |
| `wireguard_cookie` | `"0..8"` | Same initiation, inbound 64-byte type 3. Cookie Reply receiver index at offset 4. |
| `wireguard_transport` | `"0..16"` | Type 4 on remote UDP/51820, either direction, counter present, at least 32 bytes and a multiple of 16. Includes empty keepalives. |
| `gtpu_echo` | `"0..128"` | [GTPv1-U Echo](https://www.etsi.org/deliver/etsi_ts/129200_129299/129281/18.01.00_60/ts_129281v180100p.pdf), remote UDP/2152. Complete message, flags 0x32, zero TEID, exact length, sequence, zero unused bytes. Outbound request (1) or inbound response (2) with Recovery. Optional Recovery Time Stamp and Private Extension in order. |
| `l2tp_control` | `"0..256"` | [L2TPv2](https://www.rfc-editor.org/rfc/rfc2661) on UDP/1701, either endpoint. Complete control message, flags/version 0xc802, exact length, leading mandatory Message Type AVP and bounded following AVPs. No ZLB ACK. |
| `l2tp_session` | `"0..64"` | UDP/1701, either endpoint. L2TPv2 data with nonzero tunnel/session IDs. Respect optional length, sequence words and padding before the [PPP protocol field](https://www.rfc-editor.org/rfc/rfc1661). |
| `pptp_control` | `"0..12"` | [PPTP](https://www.rfc-editor.org/rfc/rfc2637) on TCP/1723, either endpoint. Aligned control header with magic cookie, type 1 through 15, matching fixed size and room for that size. No body decoding or TCP reassembly. |
| `pptp_data` | `"0..20"` | Enhanced GREv1, protocol 0x880b, nonzero Call ID, sequence and optional acknowledgment, matching payload length and PPP protocol field. Not an ACK-only packet. |
| `gre_encap` | `"0..76"` | [GREv0](https://www.rfc-editor.org/rfc/rfc2784) with optional checksum/reserved, [key and sequence](https://www.rfc-editor.org/rfc/rfc2890) words, then a supported inner header. |
| `gre_keepalive` | `"0..28"` | [PT-zero candidate](https://www.cisco.com/c/en/us/support/docs/ip/generic-routing-encapsulation-gre/63760-gre-keepalives-63760.html): exactly four zero bytes, or a plain GRE/IPv4 wrapper around those bytes with no fragmentation or IP options. |
| `vxlan` | `"0..22"` | [Classic VXLAN](https://www.rfc-editor.org/rfc/rfc7348) on UDP destination 4789, I flag set, all VNI bytes and the Ethernet II header. Both encap and vni use this predicate. |
| `geneve_encap`, `geneve_options` | `"0..320"` | [Geneve v0](https://www.rfc-editor.org/rfc/rfc8926) data on UDP destination 6081. Walk all option headers and values by length. The base C bit must match the presence of critical options. Only `geneve_options` requires a nonempty list. |

The IPsec subset excludes SPIs 0 through 255 and does not verify ICVs or
infer replay from sequence numbers. The [WireGuard formats](https://www.wireguard.com/protocol/)
require zero reserved bytes. Handshake and cookie require the initiation
sender index at offset 4 to equal the later receiver index, not the
responder's sender index. They use the same socket and ordering checks as
Echo below, with a little-endian index in place of the sequence.

For `gtpu_echo`, keep both rules non-deduplicating. Protocol IR requires
a request followed by a matching response in one transport flow: same
session, namespace, nonzero socket cookie, IP family, nonzero local port
and sequence. Up to 64 distinct outstanding keys are tracked. Retries
reuse a key; neither the exact attempt nor the peer IP is identified.
L2TP and PPTP qualify independently in either direction. Neither decodes
PPP payloads. See [session evidence](protocol-capability-map.md#tunnel-session-evidence).

GRE and Geneve accept an inner Ethernet II, IPv4 or IPv6 header. An inner
IP length must agree with the remaining wire length. The matcher requires
a contiguous, consistent prefix through that header, not the full payload.
Geneve can require 8 fixed bytes, 252 option bytes and a 60-byte IPv4 header.
Do not treat a truncated prefix as a message without options.

This subset assumes plain outer IPv4 or IPv6 and a 20-byte TCP header
where applicable, unless normalized UDP metadata supplies the IP header length. Nonzero reserved fields and extended formats
are outside the supported subset, not a judgment about receiver behavior.
There is no checksum verification, decapsulation, option interpretation or
confirmation of delivery. See [evidence limits](protocol-capability-map.md#tunnel-header-evidence).

### SOCKS5 Frame Observations

`socks5_frame_observed:<kind>` checks one aligned TCP payload on remote
port 1080. Use `tcp_packet_meta_fragment.sample_payload_offsets` with
`"0..5"` for CONNECT paths or `"0..4"` for the auth rejection entry.
Direction belongs to the kind. Length is inferred from the wire size
assuming plain IP and TCP headers; no splitting or reassembly is attempted.

| Kind | Direction and supported shape |
| --- | --- |
| `offer_none`, `offer_password` | Outbound [SOCKS5](https://www.rfc-editor.org/rfc/rfc1928) greeting containing method 0 or 2 respectively, alone or both once in either order. |
| `select_none`, `select_password` | Inbound two-byte selection of 0 or 2. |
| `auth_request` | Outbound [version 1](https://www.rfc-editor.org/rfc/rfc1929) envelope candidate. Only the first two bytes and possible total size for nonempty fields are checked. |
| `auth_ok`, `auth_denied` | Inbound two-byte status: zero or nonzero respectively. |
| `connect_request`, `connect_success`, `connect_denied` | Outbound CONNECT, inbound success (REP 0) or connection refused (REP 5). Require a zero reserved byte and exact IPv4 (10), IPv6 (22) or domain (7 plus nonzero name length) frame size. |

The package requires ordered packet stages on one socket, not a reply
in isolation. A CONNECT request cannot double as a three-byte greeting.
The matcher does not decode credentials or destination values. This is
not a raw-fact redaction policy: use synthetic or sanitized header samples.
See [the evidence limits](protocol-capability-map.md#security-and-proxy-evidence).

### Routing Packet Observations

`routing_packet_observed:<kind>` matches one aligned message in a prepared
`PacketMeta` fact. Direction and port scope are part of the kind. Use the
same predicate in program and reason rules. The ranges below are exclusive
at the upper end and configure the fragment's `sample_payload_offsets`.
The actual message may be shorter, but all bytes it requires must agree
across compact fields and sampled offsets.

| Kind | Fragment and range | Supported evidence |
| --- | --- | --- |
| `bgp_send_open`, `bgp_receive_open` | TCP `"0..284"` | Remote 179, IPv4 or IPv6. Classic BGP-4 OPEN, marker, length, version, hold time, nonzero identifier and bounded optional parameter envelopes. |
| `bgp_send_keepalive`, `bgp_receive_keepalive` | TCP `"0..19"` | Same scope. Type 4 with all-ones marker and exactly 19 declared bytes. |
| `ospf_send_hello`, `ospf_receive_hello` | UDP metadata fragment `"0..512"` | Portless IP protocol 89. OSPFv2 Hello, nonzero timers, 44 fixed bytes plus whole four-byte neighbor IDs. |
| `ospf_send_dbdesc`, `ospf_receive_dbdesc` | UDP metadata fragment `"0..512"` | Same scope. 32 fixed bytes plus whole 20-byte LSA headers. Initial DD requires I/M/MS and no summaries. |
| `rip_request` | UDP `"0..504"` | Remote 520, outbound RIPv2 IPv4 query or single whole-table request with AFI zero and metric 16. |
| `rip_response`, `rip_unreachable` | UDP `"0..504"` | Remote 520, inbound RIPv2 response. Require 1 to 25 IPv4 entries and all 32-bit metrics in 1 through 16. Unreachable additionally requires at least one 16. |

[BGP](https://www.rfc-editor.org/rfc/rfc4271) checks the leading message
only. A following frame does not extend its length. There is no TCP
reassembly, capability negotiation or extended OPEN support.
[OSPFv2](https://www.rfc-editor.org/rfc/rfc2328) and
[RIPv2](https://www.rfc-editor.org/rfc/rfc2453) use unauthenticated base
messages with a 20-byte IPv4 header. OSPF uses `udp_packet_meta_fragment`
as a packet source, not as a UDP encapsulation. No checksum or routing
state is verified. See the [evidence limits](protocol-capability-map.md#routing-message-evidence).

### Control Packet Observations

`control_packet_observed:<kind>` reads a single portless `PacketMeta` fact.
Offset zero is the ARP or ICMP header, not the Ethernet or IP header. Declare
`sample_payload_offsets` on `udp_packet_meta_fragment` as below. The fragment
name does not imply UDP or live capture. Compact fields and sampled offsets
can supply the same byte but must agree. Required bytes cannot contain gaps.

| Kind | Sample range (end excluded) | Shape |
| --- | --- | --- |
| `arp_request`, `arp_reply` | `"0..28"` | [Ethernet/IPv4 ARP](https://www.rfc-editor.org/rfc/rfc826), address lengths 6/4, outbound opcode 1 or inbound 2. |
| `icmp_echo_request`, `icmp_echo_reply` | `"0..8"` | [ICMP](https://www.rfc-editor.org/rfc/rfc792) outbound type 8 or inbound 0, code 0. |
| `icmpv6_echo_request`, `icmpv6_echo_reply` | `"0..8"` | [ICMPv6](https://www.rfc-editor.org/rfc/rfc4443) outbound type 128 or inbound 129, code 0. |
| `icmp_unreachable` | `"0..76"` | Inbound type 3, [codes 0 to 15](https://www.iana.org/assignments/icmp-parameters/icmp-parameters.xhtml). Require 8 bytes, the quoted IPv4 header including options, and 8 quoted data bytes (36 to 76 total). |
| `icmpv6_unreachable` | `"0..48"` | Inbound type 1, [codes 0 to 9](https://www.iana.org/assignments/icmpv6-parameters/icmpv6-parameters.xhtml), and a quoted IPv6 base header. |
| `ndp_solicit`, `ndp_advertise` | `"0..24"` | [NDP](https://www.rfc-editor.org/rfc/rfc4861) outbound type 135 or inbound 136, code 0. Excludes unspecified and multicast targets. |

The packaged Echo operations keep both stages (`dedupe: false`) and require
an ordered pair on one flow. Up to 64 outstanding keys are tracked by session,
namespace, nonzero socket cookie, identifier and sequence. Identifier and
sequence may be zero. Repeated outstanding keys are ambiguous; another request
at capacity stops the search without inferring a match. Candidates do not
verify checksums, peer addresses, Echo data or a quoted application's fate.

## Stages

Program `stage` and reason `event` values share the current signal vocabulary:

- `none`
- `process_bound`
- `socket_state_transition`
- `packet_observed`
- `datagram_observed`
- `route_resolved`
- `syn_seen`
- `udp_datagram_seen`
- `process_identified`
- `state_change`
- `route_changed`
- `fin_or_rst`

Program rules normally use the evidence-facing values such as
`process_bound`, `socket_state_transition`, `packet_observed`,
`datagram_observed`, and `route_resolved`. Reason rules normally use event
values such as `process_identified`, `state_change`, `packet_observed`,
`udp_datagram_seen`, and `route_changed`.

## Narrative Values

Current narrative forms are:

- `none`
- `process_bound`
- `packet_observed`
- `transport_payload_sent`
- `transport_payload_received`
- `tcp_state_transition`
- `route_changed`
- `udp_datagram_observed`
- `udp_datagram_sent`
- `udp_datagram_received`
- `static:<text>`

Examples:

```text
none
process_bound
udp_datagram_sent
static:program resolved a route for this network flow
```

DSL narrative templates do not add new kernel behavior. They only shape how
the runtime interprets facts emitted by the selected fragment templates.

## Dedupe

The fourth rule field is a boolean:

- `true`
- `false`

When `true`, the rule only contributes once per program flow.

## Fragment Parameter Schema

Fragment parameters are statically validated against fragment descriptor schema
at DSL compile time and again when building `SessionConfig`.

Current built-in parameters are:

- `tcp_packet_meta_fragment.sample_payload_offsets: string`
- `sock_lineage_fragment.capture_comm: bool`
- `udp_packet_meta_fragment.min_len: u64`
- `udp_packet_meta_fragment.sample_payload_offsets: string`

Examples:

```text
param=sock_lineage_fragment.capture_comm=false
param=udp_packet_meta_fragment.min_len=80
param=tcp_packet_meta_fragment.sample_payload_offsets=0,1,4,9
```

`sample_payload_offsets` accepts a comma-separated list of offsets or one
exclusive prefix `"0..N"` with N from 1 through 512. For example, `"0..128"`
declares offsets 0-127. Do not combine a prefix with a list. Diagnostics check
whether the declared offsets cover the predicates used by the binding.
Declarations do not recover bytes missing from the supplied packet facts.

Invalid examples:

```text
param=sock_lineage_fragment.not_a_real_param=true
param=udp_packet_meta_fragment.min_len=false
```

## Current Limits

- the DSL is intentionally small
- it compiles into `TemplateBinding`, not into new fragment descriptors
- it does not generate eBPF bytecode
- window profiles and reason profiles are still selected from built-in ids
- narrative rendering is intentionally simple
- UDP-family protocol recognition is still based on compact flow-evidence
  fingerprints, not full parser completeness
- `gewyc` is currently a separate workspace crate that still reuses
  `gewyvern`'s shared DSL/compiler library surface

## Companion Shelves

When this page feels too exact, step back to:

- [docs/dsl.md](dsl.md)

When you need authoring structure instead of field-by-field lookup, move to:

- [docs/dsl-syntax.md](dsl-syntax.md)

When you need exact package/module semantics, move to:

- [docs/book/reference-gewylang-package.md](book/reference-gewylang-package.md)

When you need compiler/lowering truth, move to:

- [docs/book/reference-ir-lowering.md](book/reference-ir-lowering.md)
- [docs/gewyc-json.md](gewyc-json.md)

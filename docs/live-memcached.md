# Observe Memcached Binary Replies

Use this for existing plaintext **classic binary** traffic on Linux IPv4
loopback. Set the client's non-root cgroup v2 directory and the server port:

```sh
sudo gewyvern capture-memcached --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 11211 --capture-seconds 15 --json
```

Wait for `capture-memcached: ready` on stderr **before connecting**. The
observer prints its JSON to stdout at the deadline or on SIGINT/SIGTERM.
It requires cgroup/BPF privileges, clang, BPF headers, libbpf and `bpf_loop`.
If testing inside a network namespace, the actual traffic must be between
loopback peers there; a Docker published port is not equivalent.

**Interpretation.** Each event is one complete *response*, not an inferred
request. GET success requires the four-byte flags prefix: an empty hit has
`result: "hit", value_bytes: 0`, while an explicit key-not-found GET response
is a miss with no value length. A quiet GET that sends no response contributes
**no event**. A NOOP is just a reply, not a count of intervening silent
requests. Numeric server status is preserved even for unrecognized errors.

GETK and GETKQ hits include `key_bytes` (1..250) and `value_bytes` (possibly
zero). These are byte counts, excluding the four flag bytes; the observer skips
the body rather than reading either the key or the value. For example,
`{"operation":"getkq","result":"hit","status":0,"key_bytes":8,"value_bytes":0}`
is an empty **hit**. An explicit GETK miss may echo its key on the wire, but
is reported as `miss` with neither length. A suppressed GETKQ miss produces no
event. Ordinary GET/GETQ hits still have only `value_bytes`.

TOUCH success is `touched`, with no value length; the Memcached flags-only
reply is not an empty cache value. TOUCH on an absent item is `not_found`.
GAT and GATQ hits are reported like GET hits, including `value_bytes: 0` for
an empty item. An explicit key-not-found read reply is a `miss`; a suppressed
GATQ miss is not an event. The expiry is in the **request**, not the reply:
the observer does not know the old or new TTL.

INCREMENT and DECREMENT success appears as `ok`, including when a missing
counter was initialized or a decrement reached zero. Only the eight-byte
response shape is checked: the observer skips the number itself and cannot
distinguish creation from modification. Status 1 on either operation is
`not_found` and status 6 is `non_numeric`; neither is a GET miss.
INCREMENTQ and DECREMENTQ normally suppress successes. An actual error
reply retains the quiet opcode (`incrementq` or `decrementq`); silence
uses no reply slots. If a peer explicitly sends a success frame, the
observer requires the same eight-byte body as for non-quiet arithmetic.
SETQ, ADDQ, REPLACEQ, DELETEQ, APPENDQ and PREPENDQ also suppress successful replies. An error
keeps its quiet operation name and numeric status: for example, `addq` /
`key_exists` (2) or `deleteq` / `not_found` (1). An explicitly observed
success for these operations must have an empty body. Neither a quiet
request nor a later NOOP proves how many writes succeeded.
For APPENDQ and PREPENDQ, Memcached 1.6.45 returned `not_stored` (5) for
a missing key and `key_exists` (2) for a stale CAS in the field trials.
These are wire statuses, not a reconstruction of the request's CAS or key.
No keys, values, flag values, opaque tokens, CAS tokens or error text are
exported. Memcached's [binary protocol reference](https://docs.memcached.org/protocols/binary/)
defines the header and quiet commands; this observer is not for text or meta protocol.

**Limits.** GET, GETQ, GETK, GETKQ, SET, ADD, REPLACE, DELETE, INCREMENT, DECREMENT,
SETQ, ADDQ, REPLACEQ, DELETEQ, INCREMENTQ, DECREMENTQ, APPEND, PREPEND,
APPENDQ, PREPENDQ, TOUCH, GAT, GATQ and NOOP
responses only. Requires a new SYN-ACK-anchored socket and contiguous TCP
data on direct unfragmented IPv4 loopback. Per run: 64 sockets, 32 replies
per socket; 16 MiB per response body and 512 parser steps per observed
payload segment. Bodies are skipped by declared length. Unsupported opcodes,
invalid shapes, partial frames, discontinuities and overflows withhold the
affected socket's events and return exit 3. Pre-attachment data increments
the unanchored counter. Exit 0 indicates complete observed framing, not that
every cache operation succeeded. No TLS, UDP, general TCP reassembly,
request correlation, installed-service integration or export/replay.

**Reproduce.** Build the Linux `production_capture_linux_tdd` test binary
with all features. As root, set `GEWY_MC_OUT` to a fresh absolute directory
and run `--exact memcached::production_cli_memcached --ignored --nocapture`.
The fixture requires Docker, nsenter and the pinned Memcached image already
present locally. It creates an unprivileged, read-only container with no
external network, no published ports and UDP disabled. Only the network
namespace is shared with the test coordinator. The `control-*` cases use a
separate local peer, not the Memcached daemon.
See the [three Linux trials](fixtures/gewyvern_memcached_cli_linux_x86_64_20261127.json)
for server/image identity, expected events, raw report hashes and segmentation.
The [counter field record](fixtures/gewyvern_memcached_counters_linux_x86_64_20261202.json)
separates real counter replies from controlled split, truncated and malformed
frames. The [quiet counter trials](fixtures/gewyvern_memcached_quiet_counters_linux_x86_64_20261202.json)
verify 40 silent changes with an independent GET, two actual errors and a NOOP
on the same connection. A quiet success *frame* was tested with a controlled
peer, not observed from the real server.
The [quiet write/delete trials](fixtures/gewyvern_memcached_quiet_mutations_linux_x86_64_20261202.json)
check all four quiet mutation errors in a 53-request pipeline. The client's
opaque IDs and byte-exact GET results verify which replies followed the errors;
the collector emits only the nine observed replies, not the 44 silent writes.
The [quiet concatenation trials](fixtures/gewyvern_memcached_quiet_concat_linux_x86_64_20261202.json)
independently check the final byte order after 17 successful append/prepend
pairs and four rejected writes. A separate controlled peer ends mid-error-frame.
The [keyed read trials](fixtures/gewyvern_memcached_keyed_get_linux_x86_64_20261202.json)
compare echoed keys and values on the client with the metadata-only report on
the same connection. Controlled peers separately check split, truncated and
inconsistent headers/bodies; an invalid socket does not export partial events.
The [expiry trials](fixtures/gewyvern_memcached_touch_linux_x86_64_20261202.json)
record independent GETs after both deadlines and compare the client's 60
requests with the 20 real replies. The other four new cases are controlled
peers, not real-server expiry evidence.

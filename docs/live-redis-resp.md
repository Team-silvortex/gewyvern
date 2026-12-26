# Observe Redis Pipeline Replies

Already have a JSON report? [Inspect saved replies and associations offline](redis-evidence.md)
with `gewyvern evidence redis --report REPORT.json --json`.

Start this on Linux **before the client connects**, using the canonical
cgroup v2 directory of the client (not Redis) and Redis's TCP port:

```sh
sudo gewyvern capture-redis-resp \
  --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 6379 --capture-seconds 15 --json
```

Wait for `capture-redis-resp: ready` on stderr. The deadline (1..300 seconds),
SIGINT or SIGTERM ends the observation and writes one JSON report to stdout.
The Linux host needs cgroup/BPF privileges, clang, BPF headers, libbpf.so.1
and the `bpf_loop` helper. Links and maps are not pinned.

**Read the result.** Each socket's `replies` lists **top-level** RESP2 frames
in wire order, including unsolicited Pub/Sub arrays, not commands or transactions. A `GET` returning
`-ERR not an error` is a `bulk_string` of 17 bytes; an actual Redis error
frame is `error`. Null bulk and zero-byte bulk are different. An array reports
its **direct** element count and the number of real error frames anywhere
inside it (`error_frames`), not their contents, positions or command names.
For example, `{"type":"array","elements":5,"error_frames":2}` is one reply,
not two top-level failures. A null array (as from a WATCH conflict) is
`null_array`; a successful empty EXEC is an array of zero elements. These
are wire shapes, not inferred transaction outcomes. Older reports without
`error_frames` did not count embedded errors; a missing field is not zero.
In the default mode neither the report nor the BPF maps store keys, commands, credentials, reply
text or bulk bodies. An exit code of 0 means the observed framing was complete,
not that the commands succeeded or that every request received an answer.

**Boundaries.** The default mode is plaintext, unfragmented IPv4 loopback client ingress
only. A new socket must have a captured SYN-ACK. The observer accepts a
contiguous stream, not general TCP reassembly. It supports simple strings,
errors, integers, bulk strings and up to two levels of arrays. A third array
level yields `array_depth_exceeded` and no replies for that socket. Limits per run: 64
sockets, 32 top-level replies per socket, 16 MiB per bulk, 128 elements per
array and 512 parser steps per observed payload segment (bulk bodies are
skipped by length). Unknown types, a gap/overlap, partial frames or a limit
return exit 3; an uncertain socket's reply list is withheld, not guessed.
Unanchored payload increments a counter without inventing a socket row.
An empty report is not evidence of a successful exchange. No TLS, RESP3,
general request correlation, service integration or export/replay is claimed.

**Time isolated requests.** Add `--request-timing` to the same command to
also observe client egress. Each measured sample names an allowlisted class
(`AUTH`, `PING`, `GET`, `BLPOP` or `BRPOP`), its zero-based `reply_index`
and `elapsed_ns` from observing the outgoing request to framing the complete
incoming reply. This includes transport and scheduling, not just Redis
execution. No arguments, keys, credentials, reply contents or absolute
timestamps are exported. A timed `BLPOP` returning `null_array` tells you
how long that exchange took, not how Redis spent the interval.

Timing is all-or-nothing per socket: at most eight serial requests, each a
single RESP2 array of at most eight bulk strings, contained in one TCP payload
segment. Split or coalesced requests, multiple replies completing in the same
segment, overlapping exchanges, unknown commands
(including subscriptions and transactions), unmatched frames and unexpected
reply types produce `timing.status: "unavailable"` with a reason and **no
samples**, not a duration of zero. Unattributable packet loss suppresses timing
across the capture. Framed replies remain available independently. Out-of-scope
timing alone does not change the capture exit code; check `timing.status`
before using durations. Omit the flag to keep the ingress-only report unchanged.
The [Linux request-timing trials](fixtures/gewyvern_redis_request_timing_linux_x86_64_20261207.json)
include both client and capture timings and five cases where samples were withheld.

**Read a mixed-connection report.** Check the exit code, the global counters,
then each socket's `outcome` and `timing`. Exit 3 alone does **not** invalidate
every socket's samples. These distinctions were checked against three live
connections to the same Redis server in the
[Linux isolation trials](fixtures/gewyvern_redis_timing_isolation_linux_x86_64_20261207.json):

| What happened | CLI exit | What remains usable |
| --- | --- | --- |
| One socket pipelined two PINGs in one payload | 0 | All framed replies; both serial sockets' timings. No samples on the pipeline. |
| One socket exceeded 32 top-level replies | 3 | The two serial sockets' replies and timings. No partial reply list or samples on the overflowing socket. |
| A fourth socket, connected before capture, sent a request after the other exchanges finished | 3 | The three tracked reply lists. No timing samples on any socket (`capture_loss`) and no invented row for the fourth. |

**Stopping with a request in flight.** Exit 0 means the observed reply frames
were complete, not that Redis finished every request. In the
[Linux stop-boundary trials](fixtures/gewyvern_redis_pending_stop_linux_x86_64_20261207.json),
Redis confirmed a client was blocked in `BLPOP`. On SIGTERM and on expiry of
`--capture-seconds`, that socket kept its two earlier replies but had
`timing.reason: "unmatched_frames"` and no samples. The other socket kept its
timings. When the client received the pop reply **before** stopping, the report
instead included the two-element array and its `BLPOP` timing. Detaching the
observer did not cancel the pending request: the writer could still wake it
and both original sockets could still `PING`. Later traffic never amended
the finished report. Do not interpret `unmatched_frames` as a Redis timeout.

**Stopping halfway through a reply is different.** In the
[1 MiB binary GET trials](fixtures/gewyvern_redis_bulk_stop_linux_x86_64_20261207.json),
the client read the RESP2 length header and half the body. Its bounded socket
receive queue still lacked the rest when the observer detached. The CLI exited
3 with `partial_frame`: it withheld that socket's whole reply list and timing,
not just the unfinished GET. An independent socket kept its replies and timings.
By contrast, when the client read the body and left just the final CRLF queued
(verified by peeking without consuming it), the CLI exited 0 and reported a
1,048,576-byte bulk string and a GET duration, just as when the application
had already consumed the CRLF. Timing ends at **frame completion at the
capture hook**, not at the application's last read.

The bulk length counts **body bytes only**. Even a zero-length bulk string
needs both bytes of the trailing CRLF. In the [terminator trials](fixtures/gewyvern_redis_terminator_linux_x86_64_20261207.json),
a loopback test relay forwarded actual Redis replies without changing their
bytes. It held back both trailer bytes on one socket and only LF on another;
both reported `partial_frame`, with no replies or timings. On a third socket
it released CR and LF separately. Only that socket reported the bulk length
(40 or 0 bytes), timed the GET, and then timed the next PING independently.
These are controlled delivery boundaries, not a claim about native Redis
packetization.

**Reproduce.** Build the Linux `production_capture_linux_tdd` test binary with
all features. As root, run its ignored `redis_resp::production_cli_redis_resp`
test with `GEWY_REDIS_RESP_OUT` set to a fresh absolute directory. It starts a
password-protected, unprivileged local `/usr/bin/redis-server` via `setpriv`
with persistence disabled. Client bytes are checked independently of the CLI;
each scenario retains its own `report.json`. See the
[original pipeline record](fixtures/gewyvern_redis_resp_cli_linux_x86_64_20261127.json)
and the [transaction record](fixtures/gewyvern_redis_transactions_linux_x86_64_20261127.json).

**Pub/Sub on the same connection.** In the [Linux Pub/Sub trials](fixtures/gewyvern_redis_pubsub_linux_x86_64_20261207.json)
one client subscribed both to a channel and to a matching pattern. The external
publisher saw delivery counts 2, 1 and 0 as the client removed each route.
The client verified the channel and pattern messages byte for byte, including
an error-shaped binary payload and an empty payload. The CLI saw their
three- and four-element arrays in wire order, with no embedded errors.
A three-element acknowledgement and a three-element channel message look
identical in the report: the observer does not export their contents.
After the last unsubscribe, the same socket's `PING / GET / INCR / PING`
pipeline returned a simple string, a 17-byte bulk string starting with
`-ERR`, a genuine error, and a final simple string. Both unsubscribe orders
run in the same test above. See the [Redis Pub/Sub delivery model](https://redis.io/docs/latest/develop/pubsub/).

**Blocking list reads.** In the [Linux blocking-list trials](fixtures/gewyvern_redis_blocking_list_linux_x86_64_20261207.json),
both `BLPOP` and `BRPOP` on an absent list timed out as `null_array`.
For a second pop, a separate writer checked that Redis listed the consumer as
blocked before pushing a binary value and an empty string onto the second
requested key. The collector recorded a two-element array with no errors;
only the client verified the selected key and which end supplied the value.
The queued `LPOP` returned the remaining element as a bulk string (0 or 31
bytes). Another `LPOP` returned `null_bulk`, whereas `LRANGE` on the drained
key returned a zero-element array. A real wrong-type error and the final
`PING` also stayed in order. A null array by itself does not establish that
a timeout occurred or how long the client waited. Both cases run in the same
Redis test above.

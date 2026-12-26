# Observe PostgreSQL Backend Events

Already have a saved report? Run `gewyvern evidence postgres --report REPORT.json`
to inspect errors and transaction states [offline](postgres-evidence.md).
This backend observer does not record frontend Sync or produce the
separate ordered exchange traces used to check extended queries.

On Linux, start the observer before your client connects. Use the client's
canonical, non-root cgroup v2 directory (not PostgreSQL's) and server port:

```sh
sudo gewyvern capture-postgres --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 5432 --capture-seconds 15 --json
```

Wait for `capture-postgres: ready` on stderr. The final JSON is written to
stdout on the deadline (1..300 seconds), SIGINT or SIGTERM. This is for
**existing plaintext IPv4 loopback test traffic**. Do not disable encryption
on production databases to use it. Requires Linux BPF privileges, libbpf,
clang, BPF headers and the `bpf_loop` helper.

**Reading a socket's events.** A `data_row` is one fully observed DataRow
frame, not a copy or validation of its column values. `ready` records the
actual ReadyForQuery state: idle (`I`), in transaction (`T`), or in failed
transaction (`E`). Only an ErrorResponse emits `error_response`. Its phase
is relative to the **first observed readiness**, not an inference about the
cause. Only the five bytes of the ErrorResponse `C` field select the bucket:

| SQLSTATE | Meaning |
| --- | --- |
| `28P01`, `22012`, `25P02` | Invalid password, division by zero, failed transaction (respectively) |
| `23502` | NOT NULL violation |
| `23503` | Foreign key violation |
| `23505` | Unique constraint violation |
| `23514` | CHECK constraint violation |
| `55P03` | Lock not available (including a conflicting `NOWAIT` or an expired `lock_timeout`) |
| `57014` | Query canceled (including a statement timeout or an explicit cancellation) |
| `other` | Any other well-formed SQLSTATE, including other class 23 codes |

These are server-reported codes, not inferred causes. In particular, a
deferred foreign key can fail at commit even after a successful insert;
the observer cannot identify the statement, table, constraint or value.
Likewise, `55P03` cannot identify the lock holder or distinguish a no-wait
request from a wait that timed out. Use the client to make that distinction;
older collector builds reported this code as `other`.
Similarly, `57014` alone cannot distinguish a statement timeout from an
explicit cancel, or identify who requested it. Older reports may bucket it as
`other`; that bucket cannot be reclassified from the report alone.
Notices, row values and human-readable error text are not searched. See the
[SQLSTATE reference](https://www.postgresql.org/docs/16/errcodes-appendix.html),
PostgreSQL's
[wire message formats](https://www.postgresql.org/docs/16/protocol-message-formats.html)
and [error fields](https://www.postgresql.org/docs/16/protocol-error-fields.html).

**Asynchronous notifications.** A `notification_response` marks one complete
backend NotificationResponse delivered on the observed connection. The report
does not contain a sender PID, channel, or payload. It does not count SQL
`NOTIFY` commands or establish whether other subscribers received a message.
Older collectors treated the first notification as an unsupported message
and withheld all events for that socket.

**Scope.** Supports new SYN-ACK-anchored direct, unfragmented IPv4 loopback TCP
connections, plaintext v3.0 backend startup and a simple-query subset. Only
types, readiness and error categories are exported; not SQL, authentication
data, backend keys or row contents. This is not a query correlator, service
export, replay, TLS/GSS decoder, COPY or extended-query tracer.
Up to 64 sockets, 32 reported events per socket, 16 MiB per message length
and 512 parser steps per observed payload segment. Large row bodies are skipped
by length. An unsupported message, discontinuity, partial frame or exhausted
budget withholds that socket's events and returns exit 3. Exit 0 describes
capture completeness, not query success. No rows observed is not evidence of
a successful connection.

**Reproduce.** Build the Linux `production_capture_linux_tdd` test binary
with all features. As root, set `GEWY_PG_OUT` to a new absolute directory and
run `--exact postgres::production_cli_postgres --ignored --nocapture`. Set
`GEWY_PG_MAJOR` to `16` (default) or `18`; the fixture expects the matching
tools under `/usr/lib/postgresql/<major>/bin` and `/usr/bin/setpriv`. It
initializes a private temporary cluster as an unprivileged user, checks psql
output independently of capture, and stops and removes its own cluster.
The [Linux field record](fixtures/gewyvern_postgres_cli_linux_x86_64_20261127.json)
includes both server versions, report hashes and the Redis transport regression.
The [integrity-constraint trials](fixtures/gewyvern_postgres_integrity_linux_x86_64_20261203.json)
show the same 23-event sequence on PostgreSQL 16.15 and 18.6. The client
verified immediate and deferred failures, and read back the surviving row
on the same connection. A NOTICE with a known code produced no error event.
In the [row-lock trials](fixtures/gewyvern_postgres_row_lock_linux_x86_64_20261207.json),
both versions emitted `55P03` for an immediate conflict and a lock timeout.
Between failures the client recovered with `ROLLBACK TO`; after the second
failure it locked another row and committed on the original connection.
A NOTICE carrying `55P03` and a row containing code-like text added no errors.
This case runs as part of the same test, using a separate, unobserved lock holder.

The [query cancellation trials](fixtures/gewyvern_postgres_cancel_linux_x86_64_20261207.json)
compare a session-local statement timeout with an explicit cancel sent by a
separate connection after the target entered its sleep. In both cases the
observer should see `57014` and failed transaction state `E`, then `25P02`
when the client tries another query. Rolling back to the savepoint restores
state `T`; committing restores `I`. The client checks the distinct server
messages and reads back writes from both sides of the savepoint on the same
connection. A NOTICE and a row mentioning `57014` must not emit an error; a
different SQLSTATE carrying `57014` in its message must remain `other`.

The [notification trials](fixtures/gewyvern_postgres_notify_linux_x86_64_20261207.json)
use one real psql session that listens on its own channel. Both versions
delivered the duplicated 6,080-byte payload once at commit, then the distinct
payload. A separate empty notification was delivered; a rolled-back notification
and a send after `UNLISTEN` were not. The client checked the actual messages;
the CLI reported just three notification events and the subsequent query's
DataRow and idle ReadyForQuery. See PostgreSQL's
[transaction rules for NOTIFY](https://www.postgresql.org/docs/16/sql-notify.html).

The [cross-connection trials](fixtures/gewyvern_postgres_deferred_notify_linux_x86_64_20261207.json)
separate the sender's commit from delivery to a listener inside a transaction.
Only the listener was in scope. After the publisher committed two notifications,
rolled back a third and disconnected, the listener still received a query row
and a transactional ReadyForQuery (`T`) without a notification. Whether the
listener then committed or rolled back, two notification frames arrived, followed
by idle ReadyForQuery (`I`). Its next query returned normally. The wire events
alone cannot distinguish those two ways of ending the listener's transaction;
the test establishes which was used and checks both payloads in the client.
Both cases run in `postgres::production_cli_postgres` with the setup above.

The [subscription-switch trials](fixtures/gewyvern_postgres_subscription_linux_x86_64_20261207.json)
test `UNLISTEN` on an old channel and `LISTEN` on a new one in the same
transaction. A control channel stayed subscribed throughout. After the switch
transaction ended, psql checked `pg_listening_channels()`; a separate publisher
then sent one message to the old channel, two to the new one and one to the
control. On commit the client received new, new, control (three CLI events).
On rollback it received old, control (two). The next query completed in both
cases. Channel identity comes from psql, not from the CLI's anonymous events.
These trials do not cover a send racing the subscription change.

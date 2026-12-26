# Did The SMTP Server Accept The Message?

A `354` reply to `DATA` tells the client to start sending the body. Acceptance
is a separate reply: the server must first receive the line containing only
a dot, then return `250`. That server has accepted responsibility for the
message; this is **not** proof of delivery to a mailbox.
See [RFC 5321, DATA](https://www.rfc-editor.org/rfc/rfc5321#section-4.1.1.4).

On Linux, select a dedicated non-root cgroup containing the **client**, not
the mail server. Attach before opening a new plaintext IPv4 loopback socket.
For example, with a local test server on port 1025:

```sh
sudo gewyvern capture-smtp --capture-cgroup /sys/fs/cgroup/my-mail-client \
  --capture-tcp-port 1025 --capture-seconds 15 --json
```

Wait for `capture-smtp: ready` on stderr before starting the transaction.
Read `connections[].events` in the JSON report:

| Observation | Interpretation |
| --- | --- |
| `data_command / 354 / ready_for_body` | Permission only. Do not count this as a successful submission. |
| `end_of_data / 250 / accepted` | The server acknowledged the dot and accepted this transaction. Later `NOOP` or `RSET` replies are not DATA events. |
| `data_command` with 4xx or 5xx | The server refused DATA before the body. |
| `end_of_data` with 4xx or 5xx | The server received the terminator but returned a temporary or permanent failure. |
| `awaiting_body_end` or `awaiting_final_reply` | No dot, or no final reply, was observed. Earlier readiness is retained; the final result is unknown. |
| `ambiguous_turn`, `limit_reached` or another framing fault | No defensible verdict. Do not reinterpret an empty event list as server rejection. |

Exit 0 means capture was complete, **including** a well-framed server
rejection. Exit 3 means capture was incomplete. The observer compares TCP
acknowledgements against the preceding complete turn on the same socket, not
timestamps. An early `250` does not become acceptance just because the client
read it after sending the dot. A dot-stuffed line (`..`) is not a terminator.
The report contains no sender, recipient, subject, message, or reply text.

**Scope.** This is a short serial DATA diagnostic, not a mail traffic decoder.
There are up to 20 client lines (including headers and body), 20 complete
server replies per socket, 16 lines per multiline reply, 998 bytes per line
excluding CRLF, a 512-step per-segment budget, and 64 sockets. Ordinary long
messages can exceed these limits. PIPELINING, AUTH, CHUNKING/BDAT, STARTTLS
and TLS sessions are not supported. Do not turn off TLS to enable capture.

For a saved JSON report, run `gewyvern evidence smtp --report REPORT.json`.
The [offline reader](smtp-evidence.md) checks these same DATA turns. Only
an independent ordered trace can show individual RCPTs and pipeline links.

The [Linux results](fixtures/gewyvern_smtp_cli_linux_x86_64_20261207.json)
separate real Mailpit acceptance from seven controlled cases. To repeat,
follow the [TCP campaign prerequisites](field-validation.md#repeat-the-tcp-peers),
set `GEWY_SMTP_OUT` to a fresh absolute path, and run the test executable
with `--ignored --exact smtp::production_cli_smtp`.

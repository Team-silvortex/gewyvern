# Review a saved protocol report

**Available since 2.10.1.** Use a saved summary to see what another
reader reported. Use the original input to check it yourself. Neither path
starts a collector, contacts a daemon or requires a Team account.

## Run the example

From the repository root, build the two CLIs into the same directory:

```sh
cargo build --locked --profile lean -p gewyvern --bin gewyvern -p leserpent-cli --bin leserpent
./target/lean/leserpent evidence review docs/examples/dns-review.json
```

The [sample summary](examples/dns-review.json) reports **1 completed
exchange on each side, difference 0**, but exits **3**. There is also a
query without a reply, a reply without a query and an ambiguous ID.
The capture is marked incomplete. The client's one timeout and one
retransmission are context, not explanations for specific gaps.

Recompute from the [synthetic UDP export](fixtures/dns-evidence-repeats-synthetic.json):

```sh
./target/lean/leserpent --json evidence diagnose dns --udp docs/fixtures/dns-evidence-repeats-synthetic.json --client-completed 1 --client-retransmissions 1 --client-timeouts 1
```

Expect `origin: "recomputed"` and the same `review` as above. To produce
the portable file directly use Gewyvern. The following also exits **3**
and prints a valid summary to standard output:

```sh
./target/lean/gewyvern evidence dns --udp docs/fixtures/dns-evidence-repeats-synthetic.json --client-completed 1 --client-retransmissions 1 --client-timeouts 1 --review-json
```

The **input** to `evidence review` is that single `protocol_review` v1
object, not a capture, the detailed Gewyvern `--json` report, or the outer
Leserpent `{schema_version, origin, review}` envelope. Leserpent checks
structure and consistency, not authenticity. It never follows references
in a summary. Paths, identities, examples and raw observations are not
included. Counts can still be sensitive; share them deliberately.

## Use the Hub

Open **Hub → Compare captures**. If **Read from connected daemons** is on,
turn it off. The top selector switches between three choices:

| Choice | Inputs | Result |
| --- | --- | --- |
| Compare captures | The existing two-source form | [Timeline](../LESERPENT.md#read-the-timeline), not a protocol verdict |
| Open a saved summary | [dns-review.json](examples/dns-review.json), then **Read summary** | Saved result, not recomputed |
| Review a protocol / DNS | The UDP export above; set all three counts to `1`, then **Check report** | Recomputed from local files |

For DNS, TCP alone is allowed. Status and client counts require UDP.
TCP candidates do not establish a retry. Matching UDP metadata does not
prove two files cover the same window.

For the other 13 protocols, choose the corresponding report. The
[count guide](cli-recipes.md#compare-client-completions) defines one
completion for each reader and the five additional units. For example:

```sh
./target/lean/leserpent evidence diagnose smtp --report docs/fixtures/smtp-evidence-recovery-synthetic.json --client-completed 3 --client-accepted-messages 0
```

There were three terminal attempts but one acceptance. The reader found
observations; the second count differs, so the final assessment is `gaps`.
The Hub and text CLI report **Counts differ**, not a gap in the underlying evidence.
Acceptance is not proof of mailbox delivery. Change `0` to `1` to get
`observed`. Leave a field blank to omit a comparison; zero is a real count.
Use only unsigned decimal counts for the same scope and interval.

## Read the result

| Exit | Meaning | What to check |
| --- | --- | --- |
| 0 | `observed` | Observations exist. They can include application errors. |
| 3 | `gaps` or `no_observations` | Inspect `evidence` before numerical differences, the coverage and each count. A difference alone does not measure loss. |
| 2 | No usable result | Check file type, selected protocol and reader availability. If the source lacks request associations, omit the counts or choose an ordered trace. |

`completion` and `secondary` are nullable, never inferred from missing
fields. `coverage.incomplete: null` means there is no capture flag for
this source. `gap_connections` counts affected connections, not events.
When both observed counts are present in a summary, accepted SMTP messages
and OTLP exports with rejected items cannot outnumber their respective
completed attempts. This does not cap client counts or assume one Kafka
batch, AMQP delivery or NATS reply per request.
The compact projection deliberately omits per-request causes. Use
[the full reader](cli-recipes.md#read-saved-reports) for that detail.

Editing inputs withdraws the current result, even if a value is later
changed back. Wait for the previous read to finish before submitting a new
one. Changing protocol clears the protocol files and counts. The timeline
form stays separate; its saved progress and receipts do not apply to these
reports. Protocol inputs are not a restart checkpoint.

The [eight desktop Lese calls](../apps/leserpent-lese/README.md#protocol-review)
act on the same controls. The host file picker supplies paths, never a
script. An `applied` diagnosis can still have `assessment: "gaps"`.

## Local readers

The CLI opens summaries itself. The desktop uses a matching `leserpentd`
as a one-shot helper, not a running service. Recomputing requires the
matching `gewyvern` executable beside `leserpent` (CLI) or `leserpentd`
(desktop). A program on `PATH` is not enough. Without `gewyvern`, use a
saved summary. Without `leserpentd`, use the CLI or restore the desktop
helper first. Inputs are bounded local files; a summary is at
most 4 KiB. The local reader does not silently retry.

For an arm64 macOS source build, `cargo dev package desktop` keeps the
default bundle small. To include the reader for local recomputation, use
`cargo dev package desktop --with-protocol-reader`. This builds the
additional executable from the same checkout before assembling the app.
It does not install the result.

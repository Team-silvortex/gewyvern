# GewyLang

<p align="center">
  <a href="README.md">Gewyvern</a> ·
  <strong>GewyLang</strong> ·
  <a href="LESERPENT.md">Leserpent</a> ·
  <a href="docs/leselang-language.md">Leselang</a> ·
  <a href="docs/index.md">Documentation</a> ·
  <a href="docs/history/index.md">Release history</a>
</p>

**What would count as evidence that a server replied?** In GewyLang you
can write that decision down, compile it and review how it changes. A
`.gewy` program selects event sources, sets an observation window and
defines rules that turn events into protocol steps and explanations.

`gewyc` is the compiler. [Gewyvern](README.md) is the debugger that runs
these programs. You can inspect a program without loading eBPF, starting
a daemon or connecting to a server. [See a real report](README.md#start-here)
or [build the two CLIs](README.md#run-it-locally). Run the commands below
from the repository root.

## Write With an Agent

Give the model [this one-page guide](docs/gewylang-agent.md) and just the
entry you want to change. Specify the evidence that should count **and**
one near miss. For example:

> In the guide's CoAP demo, flag a reply only if it takes longer than
> 29 ms. Keep both matched exchanges. Compare with the 30 ms version,
> report the completed and late counts, and distinguish synthetic input
> from observations of a real server. If you cannot run it, say so.

Ask the [compiler catalog](docs/gewyc-json.md#catalog-surface) which fields
are available before writing the program. For example,
`./target/lean/gewyc catalog transactions coap_get --json` returns the
required key and accepted retry policies without reading a source file.
Then run `./target/lean/gewyc preflight docs/examples/coap-get.preflight.json --json`.
When [the draft report](docs/gewyc-json.md#preflight-surface) says
`payload.valid: true`, run
`./target/lean/gewyc generate docs/examples/coap-get.preflight.json --out target/coap-get.generated.gewy`.
The compiler checks that the generated file compiles to the same binding.
[Verify the saved file and test its behavior](docs/gewylang-llm-guide.md#generate-a-program).
Use the [task index](docs/gewylang-llm-guide.md#task-index) for specific
syntax or compiler findings.

## Read a Program

Open the [Cassandra ERROR program](protocols/cassandra/error/main.gewy).
Start at the bottom, where the entry point chooses the rules to use:

```gewy
template :cassandra_error_path
|> window :default_5s
|> use :cassandra_error_rules
|> param :sock_lineage_fragment.capture_comm, true
```

Follow `use` up to `fn cassandra_error_rules()`. The function selects
four fragments and names three phases: `bind`, `resolve_cluster` and
`receive_error`. A `program_rule` describes a step in the flow. A
`reason_rule` describes the event that supports an explanation.
When the two share a predicate, narrative, deduplication policy and scope, use
[`observe`](docs/gewylang-llm-guide.md#rule-calls) to declare them together.

```bash
cargo run --locked -q -p gewyc -- frontend protocols/cassandra/error/main.gewy --focus graph
cargo run --locked -q -p gewyc -- protocols/cassandra/error/main.gewy
```

The first command shows the edge from the entry point to the function.
The second shows the binding: four fragments, a 5,000 ms window with
200 ms of allowed lateness, three program rules and three reason rules.
Those are instructions for interpreting evidence, not observations.

## Compare Two Programs

The [RESULT program](protocols/cassandra/result/main.gewy) and the ERROR
program both look for a reply from the same port. Their final predicates
test different values at byte offset 4. Ask the compiler which **tests**
change, ignoring unrelated source differences:

```bash
cargo run --locked -q -p gewyc -- ir protocols/cassandra/error/main.gewy --predicates --against protocols/cassandra/result/main.gewy
```

After the two fingerprints, the compiler reports:

```text
modified /program/2/args/byte_matches/0/value
modified /reason/value/2/args/byte_matches/0/value
```

The comparison goes from RESULT (`0x08`) to ERROR (`0x00`). Two paths
change because both the third program rule and the third reason rule
test the same byte. This is a **predicate diff**, not a diff of the
whole program. A byte match alone is not a full Cassandra decoder.

Now run each file against the built-in demo events:

```bash
cargo run --locked -q -- --dsl protocols/cassandra/result/main.gewy --debugger-console
cargo run --locked -q -- --dsl protocols/cassandra/error/main.gewy --debugger-console
```

| Program | Missing transition in the demo |
| --- | --- |
| RESULT | `resolve_cluster->receive_result` |
| ERROR | `resolve_cluster->receive_error` |

Both runs say `needs evidence`. Changing the program changed the question,
not the input. Neither run establishes what a real server returned.

## Replay in a Browser

The [browser playground](https://team-silvortex.github.io/gewyvern/) uses those same two source
files. Keep `error.gewy` selected and change **Demo input** from **Route only**
to **ERROR** to **RESULT**. A packet can be present without satisfying
the program's predicate.

[![GewyLang Playground showing the Cassandra ERROR source and missing transition](docs/assets/gewylang-playground.png)](https://team-silvortex.github.io/gewyvern/)

[Run offline or build from source](apps/gewylang-playground/README.md)

Use **Find opcode** to select the first `0x00`, change it to `0x08`, and
run again with **RESULT** selected. The program now emits the phase you
named `receive_error` for a RESULT byte. **Predicate diff** shows that
the reason rule still differs from the original RESULT program. That is
why the binding summary alone is not enough to review a rule change.

## Change a Parameter

For a small standalone experiment, create `example.gewy` with this complete
program. It defines a reusable function with a boolean parameter:

```gewy compile
fn udp_rules(comm: bool = false) =
  let packet = "datagram_observed:udp"
  |> fragment :udp_packet_meta_fragment
  |> fragment :sock_lineage_fragment
  |> param :sock_lineage_fragment.capture_comm, $comm
  |> operation :datagram_exchange
  |> program_rule pred: $packet, stage: :datagram_observed, narr: :udp_datagram_observed, dedupe: true

template :udp_example
|> window(duration_ms: 5000, lateness_ms: 200)
|> reason :udp_datagram_l1
|> use :udp_rules, true
```

```bash
cargo run --locked -q -p gewyc -- example.gewy
```

Look for `param=sock_lineage_fragment.capture_comm=true`. Remove
`, true` from the last line and compile again. The function now uses its
default, `false`. Now try `|> use :udp_rules, 5000`. The compiler rejects
it with `GEWYC-PARSE-ARGUMENT-TYPE-MISMATCH`: the function expects a
boolean. To see the source line and a marker under the failing call, run:

```bash
cargo run --locked -q -p gewyc -- explain example.gewy
```

Restore the boolean before continuing. To start a package with separate
entry and module files, use `cargo run --locked -q -p gewyc -- init my_app`.

## Where the Language Ends

GewyLang is a domain-specific language for composing existing runtime
capabilities. It does not turn arbitrary source into kernel bytecode.
The [Linux eBPF programs](ebpf) are written in C. The compiler and its
intermediate representations are implemented in Rust.

| Inspect | Command | What to look for |
| --- | --- | --- |
| Expanded AST | `gewyc frontend FILE` | Function calls and included modules |
| Binding IR | `gewyc FILE` | Fragments, parameters, window and rules |
| Analysis IR | `gewyc ir FILE` | The compiled model for inspection and comparison |

Continue with [your first package](docs/book/tutorial-gewylang-package.md),
the [grammar](docs/gewylang.ebnf) or the [language and compiler guide](docs/modules/gewylang.md).

# GewyLang Documentation Module

Owns the language, `gewyc`, package composition, lowering, and migration.

## Start

New to the language? [Read a real program and compare its predicates](../../GEWYLANG.md).

1. [Package tutorial](../book/tutorial-gewylang-package.md)
2. [Canonical style](../gewylang-style.md)
3. [Language and model guide](../gewylang-llm-guide.md)

For an AI agent, start with [one page](../gewylang-agent.md) and the target
`main.gewy`. Use the [task index](../gewylang-llm-guide.md#task-index) for
individual rules, not as required prompt context.

## Authoring

- [Language overview](../dsl.md)
- [Syntax](../dsl-syntax.md)
- [Vocabulary reference](../dsl-reference.md)
- [Canonical EBNF](../gewylang.ebnf)
- [Package and module reference](../book/reference-gewylang-package.md)
- [Legacy migration](../gewylang-migration.md)

## Compiler

- [Query this build's capabilities without a source file](../gewyc-json.md#catalog-surface)
- [Check a proposed combination and repair missing dependencies](../gewyc-json.md#preflight-surface)
- [Generate a self-contained program from a reviewed draft](../gewyc-json.md#generate-surface)
- [Language and IR contract](../gewylang-contract.md)
- [Generating Rust host bindings](../gewylang-contract.md#generated-rust-bindings): declare events, state, facts, effects and counter banks in the template, then rebuild.
- [Generating transaction indexes](../gewylang-contract.md#generated-indexes): declare scoped keys, owner changes, sticky aliases and first-claim sets for decoded events.
- [Compile typed guard dispatch](../gewylang-contract.md#compiled-guard-dispatch): bind host facts and lower ordered selectors, state changes and counter projections at build time.
- [Offline event transitions](../gewylang-contract.md#offline-event-transitions): [SMTP ordered turns](../smtp-evidence.md#maintaining-the-submission-rules), [Redis serial samples](../redis-evidence.md#maintaining-the-serial-rules), [Memcached quiet boundaries](../memcached-evidence.md#maintaining-the-binary-rules), [MQTT keyed delivery](../mqtt-evidence.md#maintaining-the-delivery-rules) and [Core NATS request outcomes](../nats-evidence.md#maintaining-the-routing-rules)
- [`gewylang-syntax` frontend](../../crates/gewylang-syntax)
- [`gewylang-compiler` semantic-host and materializer boundaries](../../crates/gewylang-compiler)
- [`gewylang-ir` stage values and projection-host contract](../../crates/gewylang-ir)
- [GewyLang to IR](../book/explanation-gewylang-to-ir.md)
- [Lightweight types](../book/explanation-gewylang-lightweight-types.md)
- [IR lowering](../book/reference-ir-lowering.md)
- [`gewyc` JSON](../gewyc-json.md)
- [`gewyc` field contract](../gewyc-field-contract.md)
- [`gewyc` samples](../gewyc-sample-index.md)

Protocol-specific implementation belongs to the
[protocols module](protocols.md).

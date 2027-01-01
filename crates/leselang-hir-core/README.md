# Leselang HIR Core Source Owner

This directory is excluded from the product Cargo workspace. This checkout
pins LeseLang 0.5.3 in the root workspace dependencies.
Language changes belong in [Team-silvortex/leselang](https://github.com/Team-silvortex/leselang).

The local source/test snapshot is retired. This directory contains navigation
only, not a Cargo package or another native implementation.

- [Pinned HIR core source](https://github.com/Team-silvortex/leselang/tree/4bf946f7304e55247e1cd7b174502834cfd5a697/crates/leselang-hir-core)
- [Reviewed file inventory](../../project/status/leselang-source-inventory.json)
- [Ownership and acceptance rules](../../docs/leselang-repository-handoff.md#core-snapshot-retirement)

Native library tests run upstream; product boundary tests retain recorded frozen
results through the real external core. There is no private-source test inclusion.

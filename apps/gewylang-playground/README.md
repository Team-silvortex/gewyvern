# GewyLang Playground

**[Open the playground](https://team-silvortex.github.io/gewyvern/)** · [Language guide](../../GEWYLANG.md)

**What counts as a reply?** Edit the [ERROR](../../protocols/cassandra/error/main.gewy)
and [RESULT](../../protocols/cassandra/result/main.gewy) programs and run
them against the same synthetic evidence. No server, account or live capture.

If you have the standalone `index.html`, open it in a browser with
WebAssembly and Web Workers enabled. It works offline. If you have a
source checkout, [build the single file](#build-the-single-file) first.
The HTML under `web/` is a build template, not the finished page.

![GewyLang editor and replay of the CLI demonstration](../../docs/assets/gewylang-playground.png)

## Try It

1. Keep **error.gewy** selected. With **Route only**, the last observed
   phase is `resolve_cluster`. The program lacks evidence for `receive_error`.
2. Select **ERROR**. An inbound packet now matches the program. Switch to
   **RESULT**: a reply is present, but the ERROR rule no longer matches.
3. Leave **RESULT** selected. Use **Find opcode**, change the selected
   `0x00` to `0x08`, and press **Run** or Ctrl/Command + Enter. The
   program still calls the stage `receive_error`. You changed its test,
   not its name. Compare **Predicate diff** with **gewyc**.

**Reset** restores just the selected file. Switching files keeps both drafts
in the current tab. **Save** downloads the current source as a `.gewy` file.
Reloading the page discards unsaved edits. [Continue the language tour](../../GEWYLANG.md).

## Build the Single File

From the workspace root, with the same Rust toolchain for both commands:

```bash
rustup target add wasm32-unknown-unknown
cargo run --locked --profile lean -p gewylang-playground
```

The output is `target/gewylang-playground/index.html` by default. Share
that one file or serve it as static HTML. It embeds its own styles,
browser code, examples and Wasm module. No Node, local web server or
separate Wasm download is required. Generated artifacts stay out of `main`.

## GitHub Pages

The [Pages workflow](../../.github/workflows/pages.yml) builds the standalone
file and runs the library tests and offline Chrome replay on relevant pull
requests and pushes to `main`. Only `main` publishes the tested output from
`target/gewylang-playground/`. No generated files or deployment branch are
needed. To republish, run **GewyLang Playground** from Actions on `main`.
Keep the Pages source set to **GitHub Actions** and the `github-pages`
environment restricted to `main`.

## Scope

- The browser runs the same Rust `compile_str`, `gewyc` binding renderer,
  predicate comparison and `RuntimeSession` as the native project. **Evidence**
  shows stages, missing requirements and rejections, not the full CLI
  report or a claim that the service is healthy.
- **Route only** uses the CLI's generic TCP demo. **ERROR** and **RESULT**
  model TCP port 9042 and differ only at inbound payload offset 4. These
  are metadata fixtures, not full Cassandra frames or a live decoder.
- **Predicate diff** always compares with the unedited RESULT program.
  The binding fingerprint and predicate fingerprint cover different data.
- Single-file input only, up to 16 KiB of UTF-8. A fresh worker gets
  five seconds and a 64 MiB Wasm linear-memory ceiling. No filesystem
  imports, daemon connection or network input. The language guide is
  an external link, not a runtime dependency.

## Verify

```bash
cargo test --locked --profile lean -p gewylang-playground --lib
```

For the optional end-to-end test, build the page first, set
`PLAYGROUND_CHROME` to a local Chrome or Chromium executable, then run:

```bash
cargo test --locked --profile lean -p gewylang-playground --test browser -- --ignored
```

This checks six program/input combinations, editing, stale result removal,
compiler diagnostics, draft switching, reset, rapid replay and the size
limit using a temporary browser profile.

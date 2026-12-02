# Runtime Config Contract

This is the native `gewyvern` startup contract on the development branch.
For every supported section and key, see the [runtime config reference](book/reference-runtime-config.md)
and the [copyable example](fixtures/gewyvern.toml.example).

## File Selection

1. When set, `GEWY_CONFIG_FILE` selects exactly one file. Empty, malformed,
   missing, and unreadable overrides are errors. Unset it to use discovery.
2. Otherwise load `gewyvern.toml` from the standard config root
   (`GEWY_CONFIG_HOME` can override that root).
3. If neither selects a file, use built-in defaults on a fresh install. If
   only an old `~/.gewyvern/{config.toml,gewyvern.toml}` exists, stop and report
   its path instead of silently ignoring or activating its policy.

Every selected file must declare `schema_version = 1` before the first
section. Missing or unsupported versions, unknown keys or sections, duplicate
keys, and empty or repeated section headers fail before runtime setup.
CLI service options override config defaults. Remote socket input is opt-in
and remains unverified, not authenticated.

## Upgrading An Older Install

| Old input | Replacement |
| --- | --- |
| Only a config under `~/.gewyvern/` | Preserve the original. Review a copy against the example, then put it at the standard path or point `GEWY_CONFIG_FILE` to the reviewed file. Startup no longer copies it for you. |
| No version in an existing config | After reviewing the keys, add `schema_version = 1` at the top. Keep only one declaration of each key and section. |
| `GEWY_CONFIG_FILE=""` to select defaults | Unset the variable. |
| `--socket-trust trusted-local` or mode `local` | Omit the flag for the local default or use `--ingest-mode local-advisory`. |
| `--socket-trust unsafe-remote`, `--allow-remote-socket`, or mode `remote` | Only if remote ingest is intended, use `--ingest-mode remote-advisory`. Use the full mode name in TOML too. |

Check a reviewed config with `gewyvern --list-protocols --json` before
restarting the service. Startup validation failures exit with status 2;
`--json` reports `runtime_config_load_failed` for configuration or `cli_invalid`
for a rejected argument. No config, capture history, or credentials are
deleted by this change. Protocol, DSL, certificate and certificate-state
shelves are no longer imported automatically. To reuse them, follow the
[layout upgrade guide](book/reference-runtime-layout.md#upgrade-guidance-from-older-local-installs).

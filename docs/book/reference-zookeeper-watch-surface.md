# Reference: ZooKeeper Watch Surface

Navigation: [ZooKeeper surface](docs/book/reference-zookeeper-surface.md), [protocol surface](docs/book/reference-protocol-surface.md)

This shelf covers the `watch` entry for ZooKeeper.

Use it when clients miss updates, re-register watches unexpectedly, or receive
events in a surprising order after session movement.

## Entries

- `watch`

## Signals

- Registration: an outbound setWatches, setWatches2 or addWatch opcode.
- Notification candidate: an inbound XID of -1, zero error and a prefix
  reaching the event type field at byte 23. Either marker qualifies the
  watch path. They are not matched to one another.
- Process and route lineage for the watching client.

## Operator Notes

ZooKeeper watches are one-shot and session-sensitive. Correlate watch traffic
with reconnects and znode reads before treating missed events as a pure network
loss.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `set-watch`
- `set_watch`
- `setwatches`
- `watch-event`
- `watch_event`
- `zk-watch`
- `zk_watch`
- `zookeeper-watch`
- `zookeeper_watch`

<!-- gewyvern:entry-aliases:end -->

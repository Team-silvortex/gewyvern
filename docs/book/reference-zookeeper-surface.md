# Reference: ZooKeeper Surface

ZooKeeper support gives gewyvern a coordination-service view for ensemble
session traffic, znode reads and writes, watch delivery, and ACL or auth
denial paths.

Default entry: `read`

Protocol aliases: `zk`, `zookeeper-client`, `zk-connect`, `zk_connect`, `zookeeper-connect`, `zookeeper_connect`, `zk-read`, `zk_read`, `zookeeper-read`, `zookeeper_read`, `zk-write`, `zk_write`, `zookeeper-write`, `zookeeper_write`, `zk-watch`, `zk_watch`, `zookeeper-watch`, `zookeeper_watch`, `zk-auth-denied`, `zk_auth_denied`, `zookeeper-auth-denied`, `zookeeper_auth_denied`

Navigation: [protocol surface](docs/book/reference-protocol-surface.md), [IR lowering](docs/book/reference-ir-lowering.md)

## Entries

- [`connect`](docs/book/reference-zookeeper-session-surface.md) tracks session establishment.
- [`read`](docs/book/reference-zookeeper-znode-surface.md) tracks znode read-style operations.
- [`write`](docs/book/reference-zookeeper-znode-surface.md) tracks znode mutation-style operations.
- [`watch`](docs/book/reference-zookeeper-watch-surface.md) tracks watch registration and event delivery.
- [`auth-denied`](docs/book/reference-zookeeper-session-surface.md) tracks auth and ACL denial paths.

## Operator Use

Start with `connect` when clients churn sessions or bounce between ensemble
members. Use `read` and `write` for znode data paths. Use `watch` when clients
miss updates. Use `auth-denied` when ACLs or auth schemes reject an operation.

## Limits

The [offline checks](../protocol-capability-map.md#broker-and-coordination-evidence)
use fixed positions in aligned TCP 2181 prefixes. They distinguish selected
[request opcodes](https://github.com/apache/zookeeper/blob/master/zookeeper-server/src/main/java/org/apache/zookeeper/ZooDefs.java)
and [reply fields](https://github.com/apache/zookeeper/blob/master/zookeeper-jute/src/main/resources/zookeeper.jute).
They do not reassemble records, match XIDs or decode paths, ACLs and watch
event bodies. A request marker says nothing about the operation's outcome.

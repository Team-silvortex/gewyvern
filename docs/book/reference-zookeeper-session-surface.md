# Reference: ZooKeeper Session Surface

Navigation: [ZooKeeper surface](docs/book/reference-zookeeper-surface.md), [protocol surface](docs/book/reference-protocol-surface.md)

This shelf covers the `connect` and `auth-denied` entries for ZooKeeper.

Use it to distinguish transport reachability from usable ZooKeeper session
state. A client can connect to tcp/2181 and still fail because ACLs, auth
schemes, or ensemble session handling reject the operation.

## Entries

- `connect`
- `auth-denied`

## Signals

- Connect requires a request prefix then a response prefix. Both use
  version zero and a buffer length of 16. The supported record lengths are
  44/45 and 36/37 respectively. No buffer contents or session validity
  are checked.
- Denial requires a 16-byte reply header with [NoAuth or AuthFailed](https://github.com/apache/zookeeper/blob/master/zookeeper-server/src/main/java/org/apache/zookeeper/KeeperException.java)
  at offsets 16–19 including the length prefix. The request marker for
  auth, getACL or setACL is optional and is not matched to a reply.
- Process and route lineage for the client talking to an ensemble member.

## Operator Notes

Session churn, reconnect storms, and ACL denials often look like application
flakiness. Start here before blaming znode read/write behavior.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `acl-denied`
- `acl_denied`
- `authfailed`
- `connect-request`
- `connect_request`
- `handshake`
- `noauth`
- `session`
- `zk-auth-denied`
- `zk-connect`
- `zk_auth_denied`
- `zk_connect`
- `zookeeper-auth-denied`
- `zookeeper-connect`
- `zookeeper_auth_denied`
- `zookeeper_connect`

<!-- gewyvern:entry-aliases:end -->

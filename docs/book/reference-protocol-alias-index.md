# Reference: Protocol Alias Index

Use this page when you want the current built-in alias map without scanning every protocol package manifest by hand.

This index is intended to stay synchronized with the registry-backed protocol surface in the current tree.

## Format

- `Default entry` is the canonical entry chosen when a family is selected without an explicit entry.
- `Protocol aliases` are accepted family-level spellings that resolve before entry selection.
- `Entry aliases` are accepted per-entry spellings that resolve to a canonical entry name.

## `amqp`

Default entry: `session`
Protocol aliases: `amqp-auth-denied`, `amqp-consume`, `amqp-publish`, `amqp-session`, `amqp-start`, `amqp_auth_denied`, `amqp_consume`, `amqp_publish`, `amqp_session`, `amqp_start`
Entry aliases:
- `session` (default): `amqp-session`, `amqp_session`, `connect`
- `auth-denied`: `amqp-auth-denied`, `amqp_auth_denied`, `login-denied`, `negotiate-denied`
- `consume`: `amqp-consume`, `amqp_consume`, `deliver`, `receive`
- `publish`: `amqp-publish`, `amqp_publish`, `send`
- `start`: `amqp-start`, `amqp_start`, `login`, `negotiate`

## `arp`

Default entry: `request`
Protocol aliases: `arp-reply`, `arp-request`, `arp_reply`, `arp_request`, `is-at`, `who-has`
Entry aliases:
- `request` (default): `arp-request`, `arp_request`, `neighbor-request`, `resolve-ip`, `who-has`
- `reply`: `arp-reply`, `arp_reply`, `is-at`, `mac-resolution`, `neighbor-reply`

## `bgp`

Default entry: `open`
Protocol aliases: `bgp-keepalive`, `bgp-open`, `bgp_keepalive`, `bgp_open`, `keep-alive`, `peer-open`, `session-keepalive`, `session-open`
Entry aliases:
- `open` (default): `bgp-open`, `bgp_open`, `peer-open`, `session-open`
- `keepalive`: `bgp-keepalive`, `bgp_keepalive`, `keep-alive`, `session-keepalive`

## `cassandra`

Default entry: `query`
Protocol aliases: `cassandra-authenticate`, `cassandra-error`, `cassandra-query`, `cassandra-result`, `cassandra-startup`, `cassandra_authenticate`, `cassandra_error`, `cassandra_query`, `cassandra_result`, `cassandra_startup`, `cql`, `cql-authenticate`, `cql-error`, `cql-query`, `cql-result`, `cql-startup`, `cql_authenticate`, `cql_error`, `cql_query`, `cql_result`, `cql_startup`
Entry aliases:
- `query` (default): `cassandra-query`, `cassandra_query`, `cql`, `cql-query`, `cql_query`, `request`, `select`, `statement`
- `authenticate`: `auth-required`, `auth_required`, `authenticate-required`, `authenticate_required`, `cassandra-authenticate`, `cassandra_authenticate`, `cql-authenticate`, `cql_authenticate`
- `error`: `cassandra-error`, `cassandra_error`, `cql-error`, `cql_error`, `denied`, `failure`, `server-error`
- `result`: `cassandra-result`, `cassandra_result`, `cql-result`, `cql_result`, `response`, `rows`, `success`
- `startup`: `cassandra-startup`, `cassandra_startup`, `connect`, `cql-startup`, `cql_startup`, `handshake`, `hello`

## `coap`

Default entry: `get`
Protocol aliases: `coap-delete`, `coap-post`, `coap-put`, `coap_delete`, `coap_post`, `coap_put`
Entry aliases:
- `get` (default): none
- `delete`: `coap-delete`, `coap_delete`, `destroy`, `remove`
- `post`: `coap-post`, `coap_post`, `create`, `write`
- `put`: `coap-put`, `coap_put`, `replace`, `update`

## `consul`

Default entry: `service`
Protocol aliases: `consul-agent`, `consul-catalog`, `consul-health`, `consul-kv`, `consul-service`, `consul-session`, `consul_catalog`, `consul_health`, `consul_kv`, `consul_service`, `consul_session`, `service-discovery`
Entry aliases:
- `service` (default): `consul-agent`, `consul-service`, `consul_service`, `discover`, `resolve`, `service-discovery`, `service-health`, `service_health`
- `catalog`: `consul-catalog`, `consul_catalog`, `datacenters`, `nodes`, `services`
- `health`: `check`, `checks`, `consul-health`, `consul_health`, `health-service`, `health_service`
- `kv`: `consul-kv`, `consul_kv`, `key-value`, `key_value`, `kv-get`, `kv-put`
- `session`: `consul-session`, `consul_session`, `create-session`, `create_session`, `destroy`, `lock`, `renew`

## `dhcp`

Default entry: `client`
Protocol aliases: `dhcp-discover`, `dhcp-nak`, `dhcp-request`, `dhcp_discover`, `dhcp_nak`, `dhcp_request`
Entry aliases:
- `client` (default): none
- `discover`: `dhcp-discover`, `dhcp_discover`, `lease-discover`, `offer-probe`
- `nak`: `dhcp-nak`, `dhcp_nak`, `lease-denied`, `offer-denied`
- `request`: `dhcp-request`, `dhcp_request`, `lease-request`, `renew`

## `dhcpv6`

Default entry: `solicit`
Protocol aliases: `dhcp6-rebind`, `dhcp6-release`, `dhcp6-renew`, `dhcp6-request`, `dhcp6-solicit`, `dhcp6_rebind`, `dhcp6_release`, `dhcp6_renew`, `dhcp6_request`, `dhcp6_solicit`, `dhcpv6-rebind`, `dhcpv6-release`, `dhcpv6-renew`, `dhcpv6-request`, `dhcpv6-solicit`, `dhcpv6_rebind`, `dhcpv6_release`, `dhcpv6_renew`, `dhcpv6_request`, `dhcpv6_solicit`
Entry aliases:
- `solicit` (default): `advertise-probe`, `dhcp6-solicit`, `dhcp6_solicit`, `dhcpv6-solicit`, `dhcpv6_solicit`, `lease-solicit`
- `rebind`: `dhcp6-rebind`, `dhcp6_rebind`, `dhcpv6-rebind`, `dhcpv6_rebind`, `lease-rebind`
- `release`: `dhcp6-release`, `dhcp6_release`, `dhcpv6-release`, `dhcpv6_release`, `lease-release`, `release-lease`
- `renew`: `dhcp6-renew`, `dhcp6_renew`, `dhcpv6-renew`, `dhcpv6_renew`, `lease-renew`
- `request`: `dhcp6-request`, `dhcp6_request`, `dhcpv6-request`, `dhcpv6_request`, `lease-request`, `reply`

## `dns`

Default entry: `udp`
Protocol aliases: none
Entry aliases:
- `udp` (default): none
- `error`: `dns-error`, `dns_error`, `formerr`, `nxdomain`, `refused`, `resolution-failed`, `resolution_failed`, `servfail`
- `tcp`: `dns-over-tls`, `dns-tcp`, `dns_over_tls`, `dns_tcp`, `dot`
- `tcp-error`: `dns-tcp-error`, `dns_tcp_error`, `tcp-formerr`, `tcp-nxdomain`, `tcp-refused`, `tcp-servfail`

## `elasticsearch`

Default entry: `search`
Protocol aliases: `elastic`, `elasticsearch-bulk`, `elasticsearch-health`, `elasticsearch-index`, `elasticsearch-search`, `elasticsearch_bulk`, `elasticsearch_health`, `elasticsearch_index`, `elasticsearch_search`, `es`, `es-bulk`, `es-health`, `es-index`, `es-search`, `opensearch`, `opensearch-bulk`, `opensearch-health`, `opensearch-index`, `opensearch-search`, `opensearch_bulk`, `opensearch_health`, `opensearch_index`, `opensearch_search`
Entry aliases:
- `search` (default): `elastic`, `elasticsearch-search`, `elasticsearch_search`, `es`, `es-search`, `find`, `lookup`, `opensearch`, `opensearch-search`, `opensearch_search`, `query`
- `bulk`: `batch`, `bulk-index`, `bulk_index`, `elasticsearch-bulk`, `elasticsearch_bulk`, `es-bulk`, `opensearch-bulk`, `opensearch_bulk`
- `health`: `cluster-health`, `cluster_health`, `elasticsearch-health`, `elasticsearch_health`, `es-health`, `healthcheck`, `opensearch-health`, `opensearch_health`
- `index`: `document`, `elasticsearch-index`, `elasticsearch_index`, `es-index`, `index-document`, `index_document`, `opensearch-index`, `opensearch_index`, `write`

## `etcd`

Default entry: `range`
Protocol aliases: `etcd-health`, `etcd-kv`, `etcd-lease`, `etcd-put`, `etcd-range`, `etcd-status`, `etcd-watch`, `etcd_health`, `etcd_kv`, `etcd_lease`, `etcd_put`, `etcd_range`, `etcd_status`, `etcd_watch`, `etcdctl`
Entry aliases:
- `range` (default): `etcd-kv`, `etcd-range`, `etcd_kv`, `etcd_range`, `etcdctl`, `get`, `kv-range`, `kv_range`, `read`
- `health`: `cluster-health`, `cluster_health`, `etcd-health`, `etcd-status`, `etcd_health`, `etcd_status`, `healthcheck`, `status`
- `lease`: `etcd-lease`, `etcd_lease`, `grant`, `keepalive`, `revoke`, `ttl`
- `put`: `etcd-put`, `etcd_put`, `kv-put`, `kv_put`, `set`, `write`
- `watch`: `etcd-watch`, `etcd_watch`, `observe`, `stream`, `watch-stream`, `watch_stream`

## `ftp`

Default entry: `session`
Protocol aliases: none
Entry aliases:
- `session` (default): `control`, `login`
- `active-list`: `active-directory`
- `active-retr`: `active-download`
- `active-stor`: `active-upload`
- `denied`: `login-denied`
- `list`: `directory`
- `retr`: `download`
- `stor`: `upload`

## `geneve`

Default entry: `encap`
Protocol aliases: `geneve-options`, `geneve-overlay`, `geneve-tlv`, `geneve-tunnel`, `geneve_options`, `geneve_tlv`, `geneve_tunnel`, `optioned-overlay`, `overlay-options`
Entry aliases:
- `encap` (default): `geneve-overlay`, `geneve-tunnel`, `geneve_tunnel`, `overlay-options`
- `options`: `geneve-options`, `geneve-tlv`, `geneve_options`, `geneve_tlv`, `optioned-overlay`

## `graphql`

Default entry: `query`
Protocol aliases: `gql`, `gql-mutation`, `gql-query`, `gql-subscription`, `gql_mutation`, `gql_query`, `gql_subscription`, `graphql-mutation`, `graphql-query`, `graphql-subscription`, `graphql_mutation`, `graphql_query`, `graphql_subscription`
Entry aliases:
- `query` (default): `fetch`, `gql`, `gql-query`, `gql_query`, `graphql-query`, `graphql_query`, `lookup`, `read`
- `mutation`: `change`, `command`, `gql-mutation`, `gql_mutation`, `graphql-mutation`, `graphql_mutation`, `write`
- `subscription`: `gql-subscription`, `gql_subscription`, `graphql-subscription`, `graphql_subscription`, `live`, `stream`, `subscribe`

## `gre`

Default entry: `encap`
Protocol aliases: `encapsulation`, `gre-keepalive`, `gre-tunnel`, `gre_keepalive`, `gre_tunnel`, `keep-alive`, `tunnel`, `tunnel-keepalive`
Entry aliases:
- `encap` (default): `encapsulation`, `gre-tunnel`, `gre_tunnel`, `tunnel`
- `keepalive`: `gre-keepalive`, `gre_keepalive`, `keep-alive`, `tunnel-keepalive`

## `grpc`

Default entry: `call`
Protocol aliases: `grpc-bidi`, `grpc-call`, `grpc-status`, `grpc-stream`, `grpc-trailer`, `grpc-unary`, `grpc_bidi`, `grpc_call`, `grpc_status`, `grpc_stream`, `grpc_trailer`, `grpc_unary`, `http2-rpc`, `http2_rpc`
Entry aliases:
- `call` (default): `grpc-call`, `grpc-unary`, `grpc_call`, `grpc_unary`, `http2-rpc`, `http2_rpc`, `request`, `rpc`, `unary`
- `status`: `grpc-status`, `grpc-trailer`, `grpc_status`, `grpc_trailer`, `result`, `trailer`, `trailers`
- `stream`: `bidi`, `client-stream`, `grpc-bidi`, `grpc-stream`, `grpc_bidi`, `grpc_stream`, `server-stream`, `streaming`

## `gtpu`

Default entry: `echo`
Protocol aliases: `gtp-u`, `gtp_u`
Entry aliases:
- `echo` (default): `gtp-u`, `gtp_u`

## `http`

Default entry: `request`
Protocol aliases: `http-connect`, `http-connect-auth-required`, `http-connect-auth-tunnel`, `http-connect-denied`, `http-request`, `http-server`, `http_connect`, `http_connect_auth_required`, `http_connect_auth_tunnel`, `http_connect_denied`, `http_request`, `http_server`
Entry aliases:
- `request` (default): `client`, `dns-over-https`, `dns_over_https`, `doh`, `http-client`, `http-request`, `http_client`, `http_request`
- `auth-required`: `http-connect-auth-required`, `http_connect_auth_required`
- `auth-tunnel`: `http-connect-auth-tunnel`, `http_connect_auth_tunnel`
- `connect`: `http-connect`, `http_connect`
- `denied`: `http-connect-denied`, `http_connect_denied`
- `response`: `http-server`, `http_server`, `server`

## `http3`

Default entry: `request`
Protocol aliases: `h3-request`, `h3-server`, `h3_request`, `h3_server`, `http3-server-response`
Entry aliases:
- `request` (default): `h3-request`, `h3_request`
- `close`: `connection-close`, `connection_close`, `h3-close`, `h3_close`, `http3-close`, `http3_close`, `terminate`
- `server`: `h3-server`, `h3_server`, `http3-server-response`, `http3_server_response`
- `server-close`: `h3-server-close`, `h3_server_close`, `http3-server-close`, `http3_server_close`, `response-close`, `response_close`, `server-close`, `server_close`

## `https`

Default entry: `connect`
Protocol aliases: none
Entry aliases:
- `connect` (default): none

## `hy2`

Default entry: `auth`
Protocol aliases: `hy2-auth`, `hy2-relay`, `hy2-stream`, `hy2-tcp`, `hy2-udp`, `hysteria2`, `hysteria2-auth`, `hysteria2-tcp`, `hysteria2-udp`
Entry aliases:
- `auth` (default): `hy2-auth`, `hysteria2`, `hysteria2-auth`
- `close`: `hy2-close`, `hy2_close`, `hysteria2-close`, `hysteria2_close`, `session-close`, `session_close`, `terminate`
- `tcp`: `hy2-stream`, `hy2-tcp`, `hysteria2-tcp`
- `tcp-close`: `hy2-tcp-close`, `hy2_tcp_close`, `hysteria2-tcp-close`, `hysteria2_tcp_close`, `stream-close`, `stream_close`, `tcp-close`, `tcp_close`
- `udp`: `hy2-relay`, `hy2-udp`, `hysteria2-udp`
- `udp-close`: `datagram-close`, `datagram_close`, `hy2-udp-close`, `hy2_udp_close`, `hysteria2-udp-close`, `hysteria2_udp_close`, `udp-close`, `udp_close`

## `icmp`

Default entry: `echo`
Protocol aliases: `icmp-echo`, `icmp-unreachable`, `icmp_echo`, `icmp_unreachable`, `ping`
Entry aliases:
- `echo` (default): `echo-reply`, `echo-request`, `icmp-echo`, `icmp_echo`, `ping`, `ping-check`
- `unreachable`: `dest-unreachable`, `destination-unreachable`, `host-unreachable`, `icmp-unreachable`, `icmp_unreachable`, `net-unreachable`, `port-unreachable`

## `icmpv6`

Default entry: `echo`
Protocol aliases: `icmp-v6`, `icmp6`, `icmpv6-echo`, `icmpv6-unreachable`, `icmpv6_echo`, `icmpv6_unreachable`, `ping6`
Entry aliases:
- `echo` (default): `echo-reply`, `echo-request`, `icmp-v6`, `icmp6`, `icmpv6-echo`, `icmpv6_echo`, `ping6`, `ping6-check`
- `unreachable`: `admin-prohibited`, `dest-unreachable`, `destination-unreachable`, `icmpv6-unreachable`, `icmpv6_unreachable`, `no-route`, `port-unreachable`

## `imap`

Default entry: `auth`
Protocol aliases: none
Entry aliases:
- `auth` (default): `imap-auth`, `imap_auth`, `login`
- `auth-denied`: `imap-auth-denied`, `imap_auth_denied`, `login-denied`
- `select`: `imap-select`, `imap_select`, `mailbox`

## `ipsec`

Default entry: `esp`
Protocol aliases: `ah`, `auth-header`, `authenticated-header`, `esp`, `ipsec-ah`, `ipsec-esp`, `ipsec_ah`, `ipsec_esp`, `secure-encapsulation`
Entry aliases:
- `esp` (default): `esp`, `ipsec-esp`, `ipsec_esp`, `secure-encapsulation`
- `ah`: `ah`, `auth-header`, `authenticated-header`, `ipsec-ah`, `ipsec_ah`

## `jaeger`

Default entry: `collector`
Protocol aliases: `jaeger`, `jaeger-agent`, `jaeger-agent-thrift`, `jaeger-collector`, `jaeger-dependencies`, `jaeger-query`, `jaeger-sampling`, `jaeger_agent`, `jaeger_agent_thrift`, `jaeger_collector`, `jaeger_dependencies`, `jaeger_query`, `jaeger_sampling`, `sampling-strategy`, `service-dependencies`, `trace-collector`, `trace-query`
Entry aliases:
- `collector` (default): `collector-grpc`, `collector-http`, `ingest`, `jaeger`, `jaeger-collector`, `jaeger_collector`, `span-ingest`, `span_ingest`, `trace-collector`
- `agent-thrift`: `agent`, `compact-thrift`, `compact_thrift`, `jaeger-agent`, `jaeger-agent-thrift`, `jaeger_agent`, `jaeger_agent_thrift`, `udp-agent`, `udp_agent`
- `dependencies`: `dependencies`, `dependency-graph`, `jaeger-dependencies`, `jaeger_dependencies`, `service-dependencies`, `service-graph`, `service_graph`
- `query`: `jaeger-query`, `jaeger_query`, `trace`, `trace-query`, `trace-search`, `trace_search`, `traces`
- `sampling`: `jaeger-sampling`, `jaeger_sampling`, `sampling-strategies`, `sampling-strategy`, `sampling_strategies`, `strategy`

## `kafka`

Default entry: `metadata`
Protocol aliases: `api-versions`, `api_versions`, `broker-api-versions`, `broker-metadata`, `broker-read`, `broker-write`, `broker_api_versions`, `consume`, `kafka-api-versions`, `kafka-fetch`, `kafka-metadata`, `kafka-produce`, `kafka_api_versions`, `kafka_fetch`, `kafka_metadata`, `kafka_produce`, `produce`, `topic-metadata`, `topic-read`, `topic-write`
Entry aliases:
- `metadata` (default): `broker-metadata`, `kafka-metadata`, `kafka_metadata`, `topic-metadata`
- `api-versions`: `api-versions`, `api_versions`, `broker-api-versions`, `broker-capabilities`, `broker_api_versions`, `capabilities`, `kafka-api-versions`, `kafka_api_versions`, `version-negotiation`, `version_negotiation`
- `fetch`: `broker-read`, `consume`, `kafka-fetch`, `kafka_fetch`, `topic-read`
- `produce`: `broker-write`, `kafka-produce`, `kafka_produce`, `produce`, `topic-write`

## `kerberos`

Default entry: `as`
Protocol aliases: none
Entry aliases:
- `as` (default): `initial-auth`, `login`
- `as-error`: `initial-auth-error`, `login-denied`
- `tgs`: `service-ticket`, `ticket`

## `l2tp`

Default entry: `control`
Protocol aliases: `l2tp-control`, `l2tp-data`, `l2tp-session`, `l2tp-tunnel`, `l2tp_control`, `l2tp_data`, `l2tp_session`, `l2tp_tunnel`
Entry aliases:
- `control` (default): `l2tp-control`, `l2tp-tunnel`, `l2tp_control`, `l2tp_tunnel`
- `session`: `l2tp-data`, `l2tp-session`, `l2tp_data`, `l2tp_session`

## `ldap`

Default entry: `sync`
Protocol aliases: `ldap-bind`, `ldap-bind-denied`, `ldap-constraint`, `ldap-denied`, `ldap-modify`, `ldap-search`, `ldap-session`, `ldap-sync`, `ldap-write`, `ldap_bind`, `ldap_bind_denied`, `ldap_constraint`, `ldap_denied`, `ldap_modify`, `ldap_search`, `ldap_session`, `ldap_sync`, `ldap_write`
Entry aliases:
- `sync` (default): `ldap-sync`, `ldap_sync`, `replication`
- `bind`: `auth`, `ldap-bind`, `ldap_bind`, `login`
- `bind-denied`: `auth-denied`, `ldap-bind-denied`, `ldap_bind_denied`, `login-denied`
- `constraint`: `ldap-constraint`, `ldap_constraint`
- `denied`: `ldap-denied`, `ldap_denied`
- `modify`: `ldap-modify`, `ldap_modify`
- `search`: `directory`, `ldap-search`, `ldap_search`, `query`
- `session`: `directory-session`, `ldap-session`, `ldap_session`
- `write`: `ldap-write`, `ldap_write`

## `llmnr`

Default entry: `query`
Protocol aliases: `llmnr-error`, `llmnr-query`, `llmnr-response`, `llmnr_error`, `llmnr_query`, `llmnr_response`
Entry aliases:
- `query` (default): `llmnr-query`, `llmnr_query`, `local-name-query`, `lookup`
- `error`: `formerr`, `llmnr-error`, `llmnr_error`, `local-name-failed`, `nxdomain`, `resolution-failed`, `servfail`
- `response`: `answer`, `llmnr-response`, `llmnr_response`, `local-name-answer`

## `loki`

Default entry: `push`
Protocol aliases: `log-push`, `log-tail`, `logql`, `logs-push`, `loki`, `loki-labels`, `loki-push`, `loki-query`, `loki-range-query`, `loki-ruler`, `loki-rules`, `loki-series`, `loki-tail`, `loki_labels`, `loki_push`, `loki_query`, `loki_rules`, `loki_tail`
Entry aliases:
- `push` (default): `ingest`, `ingestion`, `log-push`, `logs-push`, `loki`, `loki-push`, `loki_push`, `push-logs`, `push_logs`
- `labels`: `label`, `label-values`, `label_values`, `loki-labels`, `loki-series`, `loki_labels`, `metadata`, `series`
- `query`: `instant-query`, `instant_query`, `log-query`, `logql`, `loki-query`, `loki-range-query`, `loki_query`, `query-range`, `query_range`
- `rules`: `loki-ruler`, `loki-rules`, `loki_rules`, `rule`, `rule-groups`, `rule_groups`, `ruler`
- `tail`: `live-tail`, `live_tail`, `log-tail`, `loki-tail`, `loki_tail`, `tail-stream`, `tail_stream`

## `mdns`

Default entry: `query`
Protocol aliases: none
Entry aliases:
- `query` (default): none
- `probe`: `claim`, `conflict-check`, `mdns-probe`, `mdns_probe`
- `response`: `announcement`, `answer`, `mdns-response`, `mdns_response`

## `memcached`

Default entry: `get`
Protocol aliases: `memcached-get`, `memcached-miss`, `memcached-not-stored`, `memcached-set`, `memcached_get`, `memcached_miss`, `memcached_not_stored`, `memcached_set`
Entry aliases:
- `get` (default): `memcached-get`, `memcached-read`, `memcached_get`, `memcached_read`, `read`
- `miss`: `cache-miss`, `cache_miss`, `memcached-miss`, `memcached_miss`, `not-found`, `not_found`
- `not-stored`: `memcached-not-stored`, `memcached_not_stored`, `not_stored`, `store-miss`, `store_miss`, `write-miss`, `write_miss`
- `set`: `memcached-set`, `memcached-write`, `memcached_set`, `memcached_write`, `write`

## `mongodb`

Default entry: `command`
Protocol aliases: `mongo`, `mongo-command`, `mongo-legacy`, `mongo-opmsg`, `mongo-query`, `mongo-query-failure`, `mongo-reply`, `mongo-response`, `mongo_command`, `mongo_legacy`, `mongo_query_failure`, `mongo_reply`, `mongodb-command`, `mongodb-legacy`, `mongodb-opmsg`, `mongodb-query`, `mongodb-query-failure`, `mongodb-reply`, `mongodb-response`, `mongodb_command`, `mongodb_legacy`, `mongodb_query_failure`, `mongodb_reply`
Entry aliases:
- `command` (default): `cmd`, `mongo`, `mongo-command`, `mongo-opmsg`, `mongo_command`, `mongodb-command`, `mongodb-opmsg`, `mongodb_command`, `op-msg`, `opmsg`, `request`
- `legacy-query`: `legacy`, `mongo-legacy`, `mongo-query`, `mongo_legacy`, `mongodb-legacy`, `mongodb-query`, `mongodb_legacy`, `op-query`, `opquery`, `query`
- `query-failure`: `failure`, `legacy-failure`, `mongo-query-failure`, `mongo_query_failure`, `mongodb-query-failure`, `mongodb_query_failure`, `query-error`, `query_error`
- `reply`: `mongo-reply`, `mongo-response`, `mongo_reply`, `mongodb-reply`, `mongodb-response`, `mongodb_reply`, `op-reply`, `opreply`, `response`

## `mqtt`

Default entry: `connect`
Protocol aliases: none
Entry aliases:
- `connect` (default): `login`, `session`
- `connack`: `broker-ack`, `broker_ack`, `connect-ack`, `connect_ack`, `mqtt-connack`, `mqtt_connack`
- `disconnect`: `close`, `teardown`
- `pubcomp`: `complete`, `qos2-complete`
- `publish`: `message`, `send`
- `pubrec`: `qos2-receipt`, `stage-2`
- `pubrel`: `qos2-release`, `resume`
- `subscribe`: `listen`, `read`

## `mssql`

Default entry: `query`
Protocol aliases: `mssql-colmetadata`, `mssql-done`, `mssql-envchange`, `mssql-error`, `mssql-login`, `mssql-prelogin`, `mssql-query`, `mssql-response`, `mssql-row`, `mssql_colmetadata`, `mssql_done`, `mssql_envchange`, `mssql_error`, `mssql_login`, `mssql_prelogin`, `mssql_query`, `mssql_response`, `mssql_row`, `sql-server`, `sqlserver`, `sqlserver-colmetadata`, `sqlserver-done`, `sqlserver-envchange`, `sqlserver-error`, `sqlserver-login`, `sqlserver-prelogin`, `sqlserver-query`, `sqlserver-response`, `sqlserver-row`, `sqlserver_colmetadata`, `sqlserver_done`, `sqlserver_envchange`, `sqlserver_error`, `sqlserver_login`, `sqlserver_prelogin`, `sqlserver_query`, `sqlserver_response`, `sqlserver_row`, `tds`, `tds-colmetadata`, `tds-done`, `tds-envchange`, `tds-error`, `tds-login`, `tds-prelogin`, `tds-query`, `tds-response`, `tds-row`, `tds_colmetadata`, `tds_done`, `tds_envchange`, `tds_error`, `tds_login`, `tds_prelogin`, `tds_query`, `tds_response`, `tds_row`
Entry aliases:
- `query` (default): `batch`, `mssql-query`, `mssql_query`, `request`, `sql-batch`, `sql-server`, `sqlserver`, `sqlserver-query`, `sqlserver_query`, `tds-query`, `tds_query`
- `colmetadata`: `column-metadata`, `columns`, `metadata`, `mssql-colmetadata`, `mssql_colmetadata`, `result-shape`, `schema`, `sqlserver-colmetadata`, `sqlserver_colmetadata`, `tds-colmetadata`, `tds_colmetadata`
- `done`: `complete`, `completion`, `done-token`, `doneinproc`, `doneproc`, `mssql-done`, `mssql_done`, `sqlserver-done`, `sqlserver_done`, `tds-done`, `tds_done`
- `envchange`: `env`, `env-change`, `environment`, `mssql-envchange`, `mssql_envchange`, `session-change`, `sqlserver-envchange`, `sqlserver_envchange`, `tds-envchange`, `tds_envchange`
- `error`: `denied`, `error-token`, `failure`, `mssql-error`, `mssql_error`, `server-error`, `sqlserver-error`, `sqlserver_error`, `tds-error`, `tds_error`
- `login`: `auth`, `authenticate`, `login7`, `mssql-login`, `mssql_login`, `sqlserver-login`, `sqlserver_login`, `tds-login`, `tds_login`
- `prelogin`: `connect`, `handshake`, `mssql-prelogin`, `mssql_prelogin`, `pre-login`, `sqlserver-prelogin`, `sqlserver_prelogin`, `tds`, `tds-prelogin`, `tds_prelogin`
- `response`: `mssql-response`, `mssql_response`, `reply`, `result`, `sqlserver-response`, `sqlserver_response`, `tabular`, `tds-response`, `tds_response`
- `row`: `data-row`, `mssql-row`, `mssql_row`, `nbcrow`, `record`, `records`, `rows`, `sqlserver-row`, `sqlserver_row`, `tds-row`, `tds_row`

## `mysql`

Default entry: `session`
Protocol aliases: `mysql-auth`, `mysql-auth-denied`, `mysql-connect`, `mysql-error`, `mysql-query`, `mysql-session`, `mysql_auth`, `mysql_auth_denied`, `mysql_connect`, `mysql_error`, `mysql_query`, `mysql_session`
Entry aliases:
- `session` (default): `mysql-session`, `mysql_session`
- `auth`: `mysql-auth`, `mysql_auth`
- `auth-denied`: `handshake-denied`, `login-denied`, `mysql-auth-denied`, `mysql_auth_denied`
- `connect`: `mysql-connect`, `mysql_connect`
- `error`: `mysql-error`, `mysql_error`
- `query`: `mysql-query`, `mysql_query`

## `nats`

Default entry: `connect`
Protocol aliases: `nats-connect`, `nats-error`, `nats-pub`, `nats-publish`, `nats-server-error`, `nats-session`, `nats-sub`, `nats-subscribe`, `nats_connect`, `nats_error`, `nats_pub`, `nats_publish`, `nats_server_error`, `nats_session`, `nats_sub`, `nats_subscribe`, `protocol-error`, `protocol_error`, `server-error`, `server_error`, `subject-read`, `subject-write`
Entry aliases:
- `connect` (default): `nats-connect`, `nats-session`, `nats_connect`, `nats_session`
- `error`: `nats-error`, `nats-server-error`, `nats_error`, `nats_server_error`, `protocol-error`, `protocol_error`, `server-error`, `server_error`
- `pub`: `nats-pub`, `nats-publish`, `nats_pub`, `nats_publish`, `subject-write`
- `sub`: `nats-sub`, `nats-subscribe`, `nats_sub`, `nats_subscribe`, `subject-read`

## `nbns`

Default entry: `query`
Protocol aliases: `nbns-negative`, `nbns-query`, `nbns-response`, `nbns_negative`, `nbns_query`, `nbns_response`, `netbios-name-negative`, `netbios-name-query`, `netbios-name-response`
Entry aliases:
- `query` (default): `name-query`, `nbns-query`, `nbns_query`, `netbios-name-query`, `netbios-query`
- `negative`: `name-negative`, `name-not-found`, `nbns-negative`, `nbns_negative`, `netbios-name-negative`, `netbios-not-found`
- `response`: `name-answer`, `nbns-response`, `nbns_response`, `netbios-answer`, `netbios-name-response`

## `ndp`

Default entry: `solicit`
Protocol aliases: `ndp-advertise`, `ndp-solicit`, `ndp_advertise`, `ndp_solicit`, `neighbor-advertisement`, `neighbor-solicitation`
Entry aliases:
- `solicit` (default): `ndp-solicit`, `ndp_solicit`, `neighbor-solicitation`, `ns`, `solicitation`
- `advertise`: `advertisement`, `na`, `ndp-advertise`, `ndp_advertise`, `neighbor-advertisement`

## `ntp`

Default entry: `client`
Protocol aliases: `ntp-query`, `ntp-sync`, `ntp_query`, `ntp_sync`
Entry aliases:
- `client` (default): none
- `query`: `check`, `ntp-query`, `ntp_query`, `probe`
- `sync`: `clock-sync`, `ntp-sync`, `ntp_sync`, `time-sync`

## `ospf`

Default entry: `hello`
Protocol aliases: `database-description`, `db-description`, `dd`, `neighbor-hello`, `ospf-dbdesc`, `ospf-hello`, `ospf_dbdesc`, `ospf_hello`
Entry aliases:
- `hello` (default): `neighbor-hello`, `ospf-hello`, `ospf_hello`
- `dbdesc`: `database-description`, `db-description`, `dd`, `ospf-dbdesc`, `ospf_dbdesc`

## `otlp`

Default entry: `traces`
Protocol aliases: `opentelemetry`, `otel`, `otel-error`, `otel-logs`, `otel-metrics`, `otel-partial`, `otel-traces`, `otlp`, `otlp-error`, `otlp-export-error`, `otlp-logs`, `otlp-metrics`, `otlp-partial-success`, `otlp-traces`, `otlp_export_error`, `otlp_logs`, `otlp_metrics`, `otlp_partial_success`, `otlp_traces`
Entry aliases:
- `traces` (default): `opentelemetry`, `otel`, `otel-traces`, `otlp`, `otlp-traces`, `otlp_traces`, `span`, `spans`, `trace`, `trace-export`, `trace_export`
- `export-error`: `collector-error`, `error`, `export-failed`, `export_failed`, `otel-error`, `otlp-error`, `otlp-export-error`, `otlp_export_error`
- `logs`: `events`, `log`, `log-export`, `log_export`, `otel-logs`, `otlp-logs`, `otlp_logs`
- `metrics`: `metric`, `metric-export`, `metric_export`, `otel-metrics`, `otlp-metrics`, `otlp_metrics`, `timeseries`
- `partial-success`: `dropped-items`, `dropped_items`, `otel-partial`, `otlp-partial-success`, `otlp_partial_success`, `partial`, `partial_success`

## `pop3`

Default entry: `auth`
Protocol aliases: none
Entry aliases:
- `auth` (default): `login`, `pop3-auth`, `pop3_auth`
- `auth-denied`: `login-denied`, `pop3-auth-denied`, `pop3_auth_denied`
- `list`: `mailbox`, `pop3-list`, `pop3_list`

## `postgres`

Default entry: `query`
Protocol aliases: `postgres-auth`, `postgres-auth-denied`, `postgres-connect`, `postgres-error`, `postgres-query`, `postgres-session`, `postgres_auth`, `postgres_auth_denied`, `postgres_connect`, `postgres_error`, `postgres_query`, `postgres_session`
Entry aliases:
- `query` (default): `postgres-query`, `postgres_query`
- `auth`: `postgres-auth`, `postgres_auth`
- `auth-denied`: `login-denied`, `password-denied`, `postgres-auth-denied`, `postgres_auth_denied`
- `connect`: `postgres-connect`, `postgres_connect`
- `error`: `postgres-error`, `postgres_error`
- `session`: `auth-query`, `postgres-session`, `postgres_session`, `query-session`

## `pptp`

Default entry: `control`
Protocol aliases: `pptp-control`, `pptp-data`, `pptp-gre`, `pptp-tunnel`, `pptp_control`, `pptp_data`, `pptp_gre`, `pptp_tunnel`
Entry aliases:
- `control` (default): `pptp-control`, `pptp-tunnel`, `pptp_control`, `pptp_tunnel`
- `data`: `pptp-data`, `pptp-gre`, `pptp_data`, `pptp_gre`

## `prometheus`

Default entry: `scrape`
Protocol aliases: `alertmanager`, `metrics-scrape`, `prom`, `prom-alertmanager`, `prom-query`, `prom-remote-write`, `prom-rules`, `prom-scrape`, `prom_remote_write`, `prom_rule_eval`, `prometheus`, `prometheus-alertmanager`, `prometheus-query`, `prometheus-remote-write`, `prometheus-rule-eval`, `prometheus-rules`, `prometheus-scrape`, `prometheus_query`, `prometheus_remote_write`, `promql`
Entry aliases:
- `scrape` (default): `metrics`, `metrics-endpoint`, `metrics-scrape`, `prom`, `prom-scrape`, `prometheus`, `prometheus-scrape`, `scrape-target`, `target-scrape`
- `alertmanager`: `alert-post`, `alertmanager`, `alerts`, `notification`, `notify`, `prom-alertmanager`, `prometheus-alertmanager`
- `query`: `api-query`, `instant-query`, `instant_query`, `prom-query`, `prometheus-query`, `prometheus_query`, `promql`, `query-range`, `query_range`
- `remote-write`: `prom-remote-write`, `prom_remote_write`, `prometheus-remote-write`, `prometheus_remote_write`, `remote_write`, `samples`, `write`, `write-batch`
- `rule-eval`: `alert-state`, `alerts-state`, `prom-rules`, `prom_rule_eval`, `prometheus-rule-eval`, `prometheus-rules`, `rule_eval`, `rules`

## `quic`

Default entry: `initial`
Protocol aliases: none
Entry aliases:
- `initial` (default): none
- `bidi`: none
- `close`: `connection-close`, `connection_close`, `quic-close`, `quic_close`, `terminate`
- `crypto`: none
- `local-close`: `active-close`, `active_close`, `local-close`, `local_close`, `quic-local-close`, `quic_local_close`
- `retry`: `address-validation`, `quic-retry`, `quic_retry`, `token-challenge`
- `stream`: none

## `radius`

Default entry: `access`
Protocol aliases: `radius-challenge`, `radius-denied`, `radius_challenge`, `radius_denied`
Entry aliases:
- `access` (default): `auth`, `login`, `radius-access`, `radius_access`
- `challenge`: `mfa`, `otp`, `radius-challenge`, `radius_challenge`
- `denied`: `access-denied`, `login-denied`, `radius-denied`, `radius_denied`, `reject`

## `rdp`

Default entry: `connect`
Protocol aliases: `desktop-channel`, `desktop-connect`, `rdp-channel`, `rdp-connect`, `rdp-data`, `x224-connect`
Entry aliases:
- `connect` (default): `desktop-connect`, `rdp-connect`, `x224-connect`
- `channel`: `desktop-channel`, `rdp-channel`, `rdp-data`
- `denied`: `desktop-denied`, `negotiation-failed`, `negotiation_failure`, `rdp-denied`, `rdp-failed`, `x224-disconnect`

## `redis`

Default entry: `ping`
Protocol aliases: `redis-get`, `redis-ping`, `redis-session`, `redis-set`, `redis_get`, `redis_ping`, `redis_session`, `redis_set`
Entry aliases:
- `ping` (default): `health`, `redis-ping`, `redis_ping`
- `ask`: `cluster-ask`, `slot-ask`
- `auth-denied`: `login-denied`, `wrongpass`
- `auth-required`: `login-required`, `noauth`
- `blmove`: `blocking-left-right-move`, `blocking-right-left-move`, `list-blocking-directional-move`, `list-blocking-move`
- `blmpop`: `blocking-list-pop-many`, `list-blocking-multi-pop`
- `blpop`: `left-blocking-pop`, `list-blocking-pop-left`
- `brpop`: `list-blocking-pop-right`, `right-blocking-pop`
- `brpoplpush`: `list-blocking-move-right-to-left`, `right-blocking-pop-left-push`
- `busy`: `lua-blocked`, `script-busy`
- `busygroup`: `consumer-group-exists`, `stream-group-exists`
- `bzmpop`: `score-blocking-pop-many`, `sorted-blocking-multi-pop`
- `bzpopmax`: `score-blocking-pop-highest`, `sorted-blocking-pop-max`
- `bzpopmin`: `score-blocking-pop-lowest`, `sorted-blocking-pop-min`
- `clusterdown`: `cluster-unavailable`, `slot-map-down`
- `crossslot`: `cluster-slot-conflict`, `multi-key-slot-conflict`
- `decr`: `count-down`, `decrement`
- `del`: `delete`, `remove`
- `error`: `command-error`, `resp-error`
- `execabort`: `multi-exec-abort`, `transaction-abort`
- `exists`: `key-check`, `present`
- `expire`: `expiry`, `set-ttl`
- `get`: `kv-read`, `read`, `redis-get`, `redis_get`
- `hget`: `field-read`, `hash-read`
- `hmget`: `fields-read`, `hash-multi-read`
- `hmset`: `fields-write`, `hash-multi-write`
- `hset`: `field-write`, `hash-write`
- `incr`: `count-up`, `increment`
- `lmove`: `left-right-move`, `list-directional-move`, `list-move`, `right-left-move`
- `lmpop`: `list-multi-pop`, `list-pop-many`
- `loading`: `loading-window`, `warmup-busy`
- `lpop`: `left-pop`, `list-pop-left`
- `lpush`: `left-push`, `list-prepend`
- `masterdown`: `failover-window`, `primary-unavailable`
- `mget`: `bulk-read`, `multi-read`
- `misconf`: `persistence-misconfig`, `write-guarded`
- `moved`: `cluster-redirect`, `slot-moved`
- `mset`: `bulk-write`, `multi-write`
- `noscript`: `evalsha-miss`, `script-missing`
- `oom`: `memory-limit`, `write-over-capacity`
- `pttl`: `ms-ttl`, `precise-ttl`
- `publish`: `channel-write`, `pubsub-send`
- `readonly`: `readonly-replica`, `replica-write-denied`
- `rpop`: `list-pop-right`, `right-pop`
- `rpoplpush`: `list-move-right-to-left`, `right-pop-left-push`
- `rpush`: `list-append`, `right-push`
- `sadd`: `member-add`, `set-add`
- `session`: `connect`, `redis-session`, `redis_session`, `roundtrip`
- `set`: `kv-write`, `redis-set`, `redis_set`, `write`
- `smembers`: `members-read`, `set-read`
- `subscribe`: `channel-read`, `pubsub-listen`
- `tryagain`: `backoff-retry`, `cluster-retry`
- `ttl`: `key-ttl`, `time-to-live`
- `wrongtype`: `type-conflict`, `wrong-type`
- `xack`: `stream-ack`, `stream-acknowledge`
- `xadd`: `stream-append`, `stream-write`
- `xautoclaim`: `stream-auto-claim`, `stream-idle-reassign`
- `xclaim`: `stream-claim`, `stream-reassign`
- `xdel`: `stream-delete`, `stream-prune-entry`
- `xgroup`: `stream-consumer-group`, `stream-group`, `stream-group-create`, `stream-group-create-consumer`, `stream-group-destroy`, `stream-group-drop-consumer`, `stream-group-help`, `stream-group-list-consumers`, `stream-group-list-groups`, `stream-group-manage`, `stream-group-setid`
- `xinfo`: `stream-info`, `stream-info-consumers`, `stream-info-groups`, `stream-info-stream`, `stream-inspect`
- `xlen`: `stream-count`, `stream-length`
- `xpending`: `stream-delivery-backlog`, `stream-pending`
- `xrange`: `stream-history`, `stream-range`
- `xread`: `stream-consume`, `stream-read`
- `xreadgroup`: `stream-consumer-read`, `stream-group-read`
- `xrevrange`: `stream-history-reverse`, `stream-range-reverse`
- `xtrim`: `stream-prune`, `stream-trim`
- `zadd`: `score-add`, `sorted-add`
- `zcard`: `score-count`, `sorted-count`
- `zcount`: `score-window-count`, `sorted-range-count`
- `zincrby`: `score-bump`, `sorted-score-increment`
- `zmpop`: `score-pop-many`, `sorted-multi-pop`
- `zpopmax`: `score-pop-highest`, `sorted-pop-max`
- `zpopmin`: `score-pop-lowest`, `sorted-pop-min`
- `zrange`: `score-read`, `sorted-read`
- `zrangebyscore`: `score-window-read`, `sorted-range-score`
- `zrank`: `score-rank-member`, `sorted-member-rank`
- `zrem`: `score-remove`, `sorted-remove`
- `zrevrangebyscore`: `score-window-read-reverse`, `sorted-revrange-score`
- `zrevrank`: `score-revrank-member`, `sorted-member-revrank`
- `zscore`: `score-read-member`, `sorted-member-score`

## `rip`

Default entry: `request`
Protocol aliases: `rip-request`, `rip-response`, `rip-unreachable`, `rip-update`, `rip-withdrawal`, `rip_request`, `rip_response`, `rip_unreachable`, `rip_update`
Entry aliases:
- `request` (default): `rip-request`, `rip_request`, `route-request`, `routing-request`
- `response`: `distance-vector-update`, `rip-response`, `rip-update`, `rip_response`, `rip_update`, `route-update`
- `unreachable`: `metric16`, `rip-unreachable`, `rip-withdrawal`, `rip_unreachable`, `rip_withdrawal`, `route-unreachable`, `route-withdrawal`

## `rtsp`

Default entry: `options`
Protocol aliases: `rtsp-describe`, `rtsp-options`, `rtsp-play`, `rtsp-setup`, `rtsp_describe`, `rtsp_options`, `rtsp_play`, `rtsp_setup`
Entry aliases:
- `options` (default): `probe`, `rtsp-options`, `rtsp_options`
- `describe`: `metadata`, `rtsp-describe`, `rtsp_describe`
- `play`: `rtsp-play`, `rtsp_play`, `start`
- `setup`: `rtsp-setup`, `rtsp_setup`, `stream`

## `s3`

Default entry: `get-object`
Protocol aliases: `aws-s3`, `minio`, `object-storage`, `s3-delete`, `s3-get`, `s3-head`, `s3-list`, `s3-put`, `s3_delete`, `s3_get`, `s3_head`, `s3_list`, `s3_put`
Entry aliases:
- `get-object` (default): `aws-s3`, `download`, `get`, `get-object`, `minio`, `object-get`, `object-storage`, `object_get`, `s3-get`, `s3_get`
- `delete-object`: `delete`, `delete-object`, `object-delete`, `object_delete`, `remove`, `s3-delete`, `s3_delete`
- `head-object`: `head`, `head-object`, `metadata`, `object-head`, `object_head`, `s3-head`, `s3_head`
- `list-buckets`: `bucket-list`, `bucket_list`, `list`, `list-buckets`, `list_buckets`, `s3-list`, `s3_list`
- `put-object`: `object-put`, `object_put`, `put`, `put-object`, `s3-put`, `s3_put`, `upload`

## `sip`

Default entry: `register`
Protocol aliases: none
Entry aliases:
- `register` (default): `login`, `sip-register`, `sip_register`
- `bye`: `hangup`, `sip-bye`, `sip_bye`, `terminate`
- `denied`: `4xx`, `5xx`, `6xx`, `failed`, `rejected`, `sip-denied`, `sip_denied`
- `invite`: `call`, `session`, `sip-invite`, `sip_invite`
- `response`: `final`, `provisional`, `reply`, `sip-response`, `sip_response`

## `smb`

Default entry: `negotiate`
Protocol aliases: `session-setup`, `share-connect`, `share-negotiate`, `share-session`, `smb-negotiate`, `smb-session`, `smb-tree`, `smb2-negotiate`, `smb2-session`, `smb2-tree`, `tree-connect`
Entry aliases:
- `negotiate` (default): `share-negotiate`, `smb-negotiate`, `smb2-negotiate`
- `session`: `session-setup`, `share-session`, `smb-session`, `smb2-session`
- `tree`: `share-connect`, `smb-tree`, `smb2-tree`, `tree-connect`

## `smtp`

Default entry: `session`
Protocol aliases: none
Entry aliases:
- `session` (default): none
- `auth`: `login`
- `auth-denied`: `login-denied`
- `data`: `message`
- `data-denied`: `message-denied`
- `mail`: `sender`
- `rcpt`: `recipient`
- `rcpt-denied`: `recipient-denied`

## `snmp`

Default entry: `get`
Protocol aliases: `snmp-bulk`, `snmp-engine-sync`, `snmp-get-next`, `snmp-report`, `snmp-set`, `snmp-trap`, `snmp-trap-recv`, `snmp-unauthorized`, `snmp-v3-auth`, `snmp-v3-priv`, `snmp_bulk`, `snmp_engine_sync`, `snmp_get_next`, `snmp_report`, `snmp_set`, `snmp_trap`, `snmp_trap_recv`, `snmp_unauthorized`, `snmp_v3_auth`, `snmp_v3_priv`
Entry aliases:
- `get` (default): `query`, `read`
- `bulk`: `bulk-walk`, `snmp-bulk`, `snmp_bulk`, `table-read`
- `engine-sync`: `engine-discovery`, `report-sync`, `snmp-engine-sync`, `snmp_engine_sync`
- `get-next`: `next`, `snmp-get-next`, `snmp_get_next`, `walk`
- `inform`: `ack-notify`, `confirm-notify`
- `report`: `engine-report`, `report-pdu`, `snmp-report`, `snmp_report`
- `set`: `snmp-set`, `snmp_set`, `update`, `write`
- `trap`: `alert`, `notify`, `snmp-trap`, `snmp_trap`
- `trap-recv`: `listen-trap`, `snmp-trap-recv`, `snmp_trap_recv`, `trap-listener`
- `unauthorized`: `access-denied`, `auth-failed`, `snmp-unauthorized`, `snmp_unauthorized`
- `v3-auth`: `auth-session`, `auth-user`, `snmp-v3-auth`, `snmp_v3_auth`
- `v3-priv`: `encrypted-session`, `private-session`, `snmp-v3-priv`, `snmp_v3_priv`

## `socks5`

Default entry: `session`
Protocol aliases: `socks`, `socks5-session`, `socks5_session`
Entry aliases:
- `session` (default): `connect`, `proxy`, `socks`, `socks5-session`, `socks5_session`
- `auth`: `login`, `userpass`
- `auth-connect-denied`: `login-connect-denied`, `userpass-connect-denied`
- `auth-denied`: `login-denied`, `userpass-denied`
- `denied`: `connect-denied`

## `ssdp`

Default entry: `discovery`
Protocol aliases: none
Entry aliases:
- `discovery` (default): none
- `notify`: `advertise`, `alive`, `byebye`, `ssdp-notify`, `ssdp_notify`

## `ssh`

Default entry: `session`
Protocol aliases: none
Entry aliases:
- `session` (default): `connect`, `handshake`, `ssh-session`, `ssh_session`
- `auth`: `login`, `password`, `ssh-auth`, `ssh_auth`
- `auth-denied`: `login-denied`, `password-denied`, `ssh-auth-denied`, `ssh_auth_denied`
- `channel`: `shell`, `ssh-channel`, `ssh_channel`

## `stun`

Default entry: `binding`
Protocol aliases: `stun-allocate`, `stun-binding-error`, `stun-refresh`, `stun_allocate`, `stun_binding_error`, `stun_refresh`
Entry aliases:
- `binding` (default): none
- `allocate`: `relay`, `stun-allocate`, `stun_allocate`, `turn-allocate`
- `binding-error`: `binding-denied`, `binding-error`, `stun-binding-error`, `stun_binding_error`
- `refresh`: `keepalive`, `stun-refresh`, `stun_refresh`, `turn-refresh`

## `syslog`

Default entry: `udp`
Protocol aliases: `syslog-secure`, `syslog-tcp`, `syslog-tls`, `syslog-udp`, `syslog_tcp`, `syslog_tls`, `syslog_udp`
Entry aliases:
- `udp` (default): `datagram`, `message`, `rfc3164`, `rfc5424`, `syslog-udp`, `syslog_udp`
- `tcp`: `octet-counted`, `stream`, `syslog-tcp`, `syslog_tcp`, `tcp-stream`
- `tls`: `rfc5425`, `secure`, `syslog-secure`, `syslog-tls`, `syslog_secure`, `syslog_tls`, `tls-transport`

## `tftp`

Default entry: `read`
Protocol aliases: `tftp-error`, `tftp-read`, `tftp-rrq`, `tftp-write`, `tftp-wrq`, `tftp_error`, `tftp_rrq`, `tftp_wrq`
Entry aliases:
- `read` (default): `download`, `get`, `rrq`, `tftp-read`, `tftp-rrq`, `tftp_read`, `tftp_rrq`
- `error`: `error-packet`, `failed-transfer`, `tftp-error`, `tftp_error`, `transfer-error`
- `write`: `put`, `tftp-write`, `tftp-wrq`, `tftp_write`, `tftp_wrq`, `upload`, `wrq`

## `tls`

Default entry: `client`
Protocol aliases: none
Entry aliases:
- `client` (default): `initiator`, `tls-client`, `tls_client`
- `alert`: `alert-record`, `close-notify`, `failure`, `handshake-alert`, `ssl-alert`, `ssl_alert`, `tls-alert`, `tls_alert`
- `certificate`: `cert`, `cert-chain`, `certificate-chain`, `ssl-certificate`, `ssl_certificate`, `tls-certificate`, `tls_certificate`, `x509`, `x509-chain`
- `server`: `acceptor`, `tls-server`, `tls_server`

## `vxlan`

Default entry: `encap`
Protocol aliases: `overlay`, `tenant-overlay`, `vni`, `vni-overlay`, `vxlan-tunnel`, `vxlan-vni`, `vxlan_tunnel`, `vxlan_vni`
Entry aliases:
- `encap` (default): `overlay`, `vni-overlay`, `vxlan-tunnel`, `vxlan_tunnel`
- `vni`: `tenant-overlay`, `vni`, `vxlan-vni`, `vxlan_vni`

## `websocket`

Default entry: `upgrade`
Protocol aliases: `websocket-close`, `websocket-frame`, `websocket-upgrade`, `websocket_close`, `websocket_frame`, `websocket_upgrade`, `ws`, `ws-close`, `ws-frame`, `ws-upgrade`, `ws_close`, `ws_frame`, `ws_upgrade`
Entry aliases:
- `upgrade` (default): `handshake`, `http-upgrade`, `switching-protocols`, `websocket-upgrade`, `websocket_upgrade`, `ws`, `ws-upgrade`, `ws_upgrade`
- `close`: `close-frame`, `shutdown`, `teardown`, `websocket-close`, `websocket_close`, `ws-close`, `ws_close`
- `frame`: `binary`, `data`, `message`, `text`, `websocket-frame`, `websocket_frame`, `ws-frame`, `ws_frame`

## `wireguard`

Default entry: `handshake`
Protocol aliases: none
Entry aliases:
- `handshake` (default): none
- `cookie`: `cookie-reply`, `wireguard-cookie`, `wireguard_cookie`
- `transport`: `data`, `session`, `wireguard-data`, `wireguard_data`

## `zookeeper`

Default entry: `read`
Protocol aliases: `zk`, `zk-auth-denied`, `zk-connect`, `zk-read`, `zk-watch`, `zk-write`, `zk_auth_denied`, `zk_connect`, `zk_read`, `zk_watch`, `zk_write`, `zookeeper-auth-denied`, `zookeeper-client`, `zookeeper-connect`, `zookeeper-read`, `zookeeper-watch`, `zookeeper-write`, `zookeeper_auth_denied`, `zookeeper_connect`, `zookeeper_read`, `zookeeper_watch`, `zookeeper_write`
Entry aliases:
- `read` (default): `exists`, `get`, `get-children`, `get_children`, `getdata`, `zk`, `zk-read`, `zk_read`, `zookeeper-client`, `zookeeper-read`, `zookeeper_read`
- `auth-denied`: `acl-denied`, `acl_denied`, `authfailed`, `noauth`, `zk-auth-denied`, `zk_auth_denied`, `zookeeper-auth-denied`, `zookeeper_auth_denied`
- `connect`: `connect-request`, `connect_request`, `handshake`, `session`, `zk-connect`, `zk_connect`, `zookeeper-connect`, `zookeeper_connect`
- `watch`: `set-watch`, `set_watch`, `setwatches`, `watch-event`, `watch_event`, `zk-watch`, `zk_watch`, `zookeeper-watch`, `zookeeper_watch`
- `write`: `create`, `delete`, `mutation`, `set-data`, `setdata`, `zk-write`, `zk_write`, `zookeeper-write`, `zookeeper_write`

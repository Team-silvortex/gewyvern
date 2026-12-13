# Reference: Elasticsearch Surface

The Elasticsearch fixtures recognize selected plaintext HTTP/1 requests on
TCP 9200 or 80. They cover a subset of the [REST API routes](https://github.com/elastic/elasticsearch/tree/main/rest-api-spec/src/main/resources/rest-api-spec/api).

Default entry: `search`

Protocol aliases: `elastic`, `opensearch`, `es`, `elasticsearch-health`, `elasticsearch_health`, `opensearch-health`, `opensearch_health`, `es-health`, `elasticsearch-search`, `elasticsearch_search`, `opensearch-search`, `opensearch_search`, `es-search`, `elasticsearch-index`, `elasticsearch_index`, `opensearch-index`, `opensearch_index`, `es-index`, `elasticsearch-bulk`, `elasticsearch_bulk`, `opensearch-bulk`, `opensearch_bulk`, `es-bulk`

Navigation: [protocol surface](docs/book/reference-protocol-surface.md), [IR lowering](docs/book/reference-ir-lowering.md)

## Entries

- [`health`](docs/book/reference-elasticsearch-health-surface.md) matches GET on `/_cluster/health` with an optional index segment.
- [`search`](docs/book/reference-elasticsearch-search-surface.md) matches GET or POST on `/_search` or `/{index}/_search`.
- [`index`](docs/book/reference-elasticsearch-mutation-surface.md) matches PUT or POST on `/{index}/_doc/{id}`, or POST on `/{index}/_doc`.
- [`bulk`](docs/book/reference-elasticsearch-mutation-surface.md) matches POST or PUT on `/_bulk` or `/{index}/_bulk`.

## Operator Use

Start with `search` when query behavior is unclear. Use `health` when the
client can connect but the cluster may be degraded. Use `index` for single
document writes and `bulk` when HTTP success may hide per-item failures.

## Limits

The [offline checks](../protocol-capability-map.md#http-api-request-evidence)
require a complete request line in the first 128 bytes of one packet. An
inbound `HTTP/` prefix is not a correlated response or a success signal.
These requests do not identify the server implementation, decode Query DSL
or establish shard health, document persistence or per-item outcomes.

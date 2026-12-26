# Runtime Documentation Module

Owns runtime architecture, evidence flow, diagnosis, service behavior, and
machine-facing contracts.

## Start

1. [Architecture blueprint](../architecture-blueprint.md)
2. [System map](../system.md)
3. [Gewy-to-runtime walkthrough](../book/explanation-gewy-to-runtime.md)

## Contracts

- [Machine contract](../machine-contract.md)
- Saved [DNS](../dns-evidence.md), [HTTP/1.1](../http-evidence.md),
  [HTTP/2](../http2-evidence.md), [gRPC](../grpc-evidence.md), [OTLP](../otlp-evidence.md),
  [Redis RESP2](../redis-evidence.md), [PostgreSQL](../postgres-evidence.md),
  [MySQL Classic](../mysql-evidence.md), [Memcached](../memcached-evidence.md),
  [MQTT 3.1.1](../mqtt-evidence.md), [Kafka Produce](../kafka-evidence.md),
  [AMQP 0-9-1](../amqp-evidence.md), [Core NATS](../nats-evidence.md)
  and [SMTP](../smtp-evidence.md) diagnostics
- [Runtime configuration](../runtime-config-contract.md)
- [Certificate policy](../runtime-certificate-policy-contract.md)
- [Export format](../export-format-contract.md)
- [Runtime layout](../book/reference-runtime-layout.md)
- [Runtime events](../book/reference-runtime-events.md)

## Internals

- [Architecture details](../architecture.md)
- [Module blueprint](../architecture-blueprint-modules.md)
- [Module boundaries](../module-boundaries.md)
- [Diagnosis spine](../book/reference-diagnosis-spine.md)
- [Conservative diagnosis](../book/explanation-conservative-diagnosis.md)
- [Dataflow topology](../book/explanation-dataflow-topology.md)

Operational procedures belong to the [operations module](operations.md).

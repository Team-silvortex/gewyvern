//! Bundled readers, in CLI help order. Each row names a library and CLI
//! module. `=> rules(cause)` selects a reviewed .gewy file
//! and, when present, its cause event. Files on disk never opt themselves in.
macro_rules! readers {
    ($register:ident) => {
        catalog::readers! { @rows $register;
            dns(custom) => pairing;
            http("HTTP", compare(TimingRequired)) => response;
            http2("HTTP/2", compare(OrderedTraceRequired)) => stream;
            grpc("gRPC", compare(OrderedTraceRequired)) => status;
            otlp("OTLP", compare(ExportTraceRequired), also("--client-rejected-exports", compare_rejected_exports)) => export;
            redis("Redis", compare(TimingRequired)) => serial;
            postgres("PostgreSQL", framed, compare(OrderedTraceRequired)) => cycle;
            mysql("MySQL", framed, compare(OrderedTraceRequired)) => command;
            memcached("Memcached", framed, compare(OrderedTraceRequired)) => binary;
            mqtt("MQTT", framed, compare(OrderedTraceRequired)) => delivery;
            kafka("Kafka", compare(OrderedTraceRequired), also("--client-acknowledged-batches", compare_acknowledged_batches)) => produce;
            amqp("AMQP", compare(OrderedTraceRequired), also("--client-settled-deliveries", compare_settled_deliveries)) => settlement;
            nats("NATS", framed, compare(OrderedTraceRequired), also("--client-received-replies", compare_received_replies)) => routing;
            smtp("SMTP", framed, compare(OrderedTraceRequired), also("--client-accepted-messages", compare_accepted_messages)) => submission(flow);
        }
    };

    // Parse the row syntax once. Consumers can ignore the other projection.
    (@rows $register:ident; $($reader:ident $cli:tt => $rules:ident $(($cause:ident))?;)+) => {
        $register! {
            readers { $($reader $cli;)+ }
            policies {
                $(
                    $reader $rules (concat!(stringify!($reader), "_", stringify!($rules)))
                        [$($cause)?];
                )+
            }
        }
    };
}

pub(crate) use readers;

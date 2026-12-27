//! Bundled readers, in CLI help order. Each row names a library and CLI
//! module. `=> rules(cause)` selects a reviewed .gewy file
//! and, when present, its cause event. Files on disk never opt themselves in.
macro_rules! readers {
    ($register:ident) => {
        catalog::readers! { @rows $register;
            dns(custom) => pairing;
            http("HTTP") => response;
            http2("HTTP/2") => stream;
            grpc("gRPC") => status;
            otlp("OTLP") => export;
            redis("Redis") => serial;
            postgres("PostgreSQL", framed) => cycle;
            mysql("MySQL", framed) => command;
            memcached("Memcached", framed) => binary;
            mqtt("MQTT", framed) => delivery;
            kafka("Kafka") => produce;
            amqp("AMQP") => settlement;
            nats("NATS", framed) => routing;
            smtp("SMTP", framed) => submission(flow);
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

//! Read-only diagnostics for saved observations. Never reattach a collector or
//! use a saved narrative, protocol IR or model opinion as primary evidence.
pub mod dns;
pub mod grpc;
pub mod otlp;

pub use framed::InputError as FramedInputError;
use gewyvern_evidence::framed;
pub use gewyvern_evidence::{Assessment, CompletionCheck, CompletionRelation, TcpCounters};
pub use gewyvern_evidence_amqp as amqp;
pub use gewyvern_evidence_dns::{CaptureView, StatusCheck};
pub use gewyvern_evidence_http as http;
pub use gewyvern_evidence_http2 as http2;
pub use gewyvern_evidence_kafka as kafka;
pub use gewyvern_evidence_memcached as memcached;
pub use gewyvern_evidence_mqtt as mqtt;
pub use gewyvern_evidence_mysql as mysql;
pub use gewyvern_evidence_nats as nats;
pub use gewyvern_evidence_postgres as postgres;
pub use gewyvern_evidence_redis as redis;
pub use gewyvern_evidence_smtp as smtp;

#[cfg(test)]
mod catalog;

#[cfg(test)]
macro_rules! check_offline_only {
    (readers $readers:tt policies { $($reader:ident $rules:ident $template:tt $cause:tt;)* }) => {
        #[test]
        fn saved_policies_are_not_live_dsl_programs() {
            $(
                let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/evidence/",
                    stringify!($reader), "/", stringify!($rules), ".gewy");
                let source = std::fs::read_to_string(path).unwrap();
                assert!(crate::dsl::compile_str(&source).is_err(), "{path}");
            )*
        }
    };
}

#[cfg(test)]
catalog::readers!(check_offline_only);

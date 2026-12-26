//! Selected Apache Kafka protocol error table entries. A retriable flag is
//! a property of a code, not evidence that a producer tried again.
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct BrokerError {
    pub code: i16,
    pub name: Option<&'static str>,
    pub retriable: Option<bool>,
}

impl BrokerError {
    pub(super) fn from_code(code: i16) -> Self {
        let (name, retriable) = match code {
            -1 => ("UNKNOWN_SERVER_ERROR", false),
            2 => ("CORRUPT_MESSAGE", true),
            3 => ("UNKNOWN_TOPIC_OR_PARTITION", true),
            5 => ("LEADER_NOT_AVAILABLE", true),
            6 => ("NOT_LEADER_OR_FOLLOWER", true),
            7 => ("REQUEST_TIMED_OUT", true),
            9 => ("REPLICA_NOT_AVAILABLE", true),
            10 => ("MESSAGE_TOO_LARGE", false),
            13 => ("NETWORK_EXCEPTION", true),
            17 => ("INVALID_TOPIC_EXCEPTION", false),
            18 => ("RECORD_LIST_TOO_LARGE", false),
            19 => ("NOT_ENOUGH_REPLICAS", true),
            20 => ("NOT_ENOUGH_REPLICAS_AFTER_APPEND", true),
            21 => ("INVALID_REQUIRED_ACKS", false),
            29 => ("TOPIC_AUTHORIZATION_FAILED", false),
            31 => ("CLUSTER_AUTHORIZATION_FAILED", false),
            32 => ("INVALID_TIMESTAMP", false),
            42 => ("INVALID_REQUEST", false),
            43 => ("UNSUPPORTED_FOR_MESSAGE_FORMAT", false),
            44 => ("POLICY_VIOLATION", false),
            45 => ("OUT_OF_ORDER_SEQUENCE_NUMBER", false),
            46 => ("DUPLICATE_SEQUENCE_NUMBER", false),
            47 => ("INVALID_PRODUCER_EPOCH", false),
            48 => ("INVALID_TXN_STATE", false),
            49 => ("INVALID_PRODUCER_ID_MAPPING", false),
            53 => ("TRANSACTIONAL_ID_AUTHORIZATION_FAILED", false),
            56 => ("KAFKA_STORAGE_ERROR", true),
            59 => ("UNKNOWN_PRODUCER_ID", false),
            87 => ("INVALID_RECORD", false),
            90 => ("PRODUCER_FENCED", false),
            100 => ("UNKNOWN_TOPIC_ID", true),
            _ => {
                return Self {
                    code,
                    name: None,
                    retriable: None,
                };
            }
        };
        Self {
            code,
            name: Some(name),
            retriable: Some(retriable),
        }
    }
}

use crate::local_name_fixture::LocalNameEntry;
use gewyvern::ledger::PacketDir::{Egress, Ingress};

const PORT: u16 = 5355;
const OTHER_LOCAL_NAME_PORT: u16 = 137;

#[test]
fn llmnr_query_runtime_path_materializes_local_name_ir() {
    let entry = LocalNameEntry::new("llmnr", "query", "local-name-query-path");
    let query = &[0x12, 0x34, 0, 0];
    entry.check(Egress, PORT, query, Some("send_query"));
    entry.check(Ingress, PORT, query, None);
    entry.check(Egress, OTHER_LOCAL_NAME_PORT, query, None);
    entry.check(Egress, PORT, &[0x12, 0x34, 0x80, 0], None);
    entry.check(Egress, PORT, &query[..2], None);
}

#[test]
fn llmnr_response_runtime_path_materializes_local_name_answer_ir() {
    let entry = LocalNameEntry::new("llmnr", "response", "local-name-response-path");
    let response = &[0x12, 0x34, 0x80, 0];
    entry.check(Ingress, PORT, response, Some("receive_response"));
    entry.check(
        Ingress,
        PORT,
        &[0x12, 0x34, 0x80, 3],
        Some("receive_response"),
    );
    entry.check(Egress, PORT, response, None);
    entry.check(Ingress, OTHER_LOCAL_NAME_PORT, response, None);
}

#[test]
fn llmnr_response_runtime_ir_does_not_materialize_for_query_flags() {
    let entry = LocalNameEntry::new("llmnr", "response", "local-name-response-path");
    entry.check(Ingress, PORT, &[0x12, 0x34, 0, 0], None);
    entry.check(Ingress, PORT, &[0x12, 0x34], None);
}

#[test]
fn llmnr_error_runtime_path_materializes_local_name_error_ir() {
    let entry = LocalNameEntry::new("llmnr", "error", "local-name-error-path");
    for code in 0..=15 {
        let phase = match code {
            1 => Some("receive_formerr"),
            2 => Some("receive_servfail"),
            3 => Some("receive_nxdomain"),
            _ => None,
        };
        entry.check(Ingress, PORT, &[0x12, 0x34, 0x80, 0xa0 | code], phase);
    }
    let response = &[0x12, 0x34, 0x80, 3];
    entry.check(Ingress, PORT, &response[..3], None);
    entry.check(Egress, PORT, response, None);
    entry.check(Ingress, OTHER_LOCAL_NAME_PORT, response, None);
    entry.check(Ingress, PORT, &[0x12, 0x34, 0, 3], None);
}

use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub(crate) const BACKEND: &str =
    include_str!("../../../docs/fixtures/postgres-evidence-backend-synthetic.json");

#[derive(Deserialize)]
pub(crate) struct Trace {
    pub state: u32,
    pub fault: u32,
    pub segments: u32,
    pub items: Vec<u32>,
}

pub(crate) fn traces() -> &'static [Trace; 4] {
    static TRACES: OnceLock<[Trace; 4]> = OnceLock::new();
    TRACES.get_or_init(|| {
        let output = crate::live_capture::test_memory::run(
            "postgres",
            include_str!("../../../ebpf/production/postgres.bpf.c"),
            include_str!("memory.c"),
        );
        let mut rows = serde_json::Deserializer::from_slice(&output).into_iter::<Trace>();
        let traces = std::array::from_fn(|_| rows.next().unwrap().unwrap());
        assert!(rows.next().is_none());
        traces
    })
}

#[test]
fn split_backend_frames_agree_with_the_saved_report_and_do_not_search_values() {
    let [backend, startup, unsupported, partial] = traces();
    let input: Value = serde_json::from_str(BACKEND).unwrap();
    for (i, trace) in [backend, startup].iter().enumerate() {
        let events = trace
            .items
            .iter()
            .map(|&n| super::event(n).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(json!(events), input["connections"][i]["events"]);
        assert_eq!(
            trace.segments,
            input["connections"][i]["server_payload_segments"]
        );
    }
    assert_ne!(partial.state, 0);
    assert_eq!(unsupported.fault, 3);
    let report = crate::evidence::postgres::diagnose(BACKEND).unwrap();
    assert_eq!(report.totals.errors, 3);
    assert!(!report.totals.errors_by_sqlstate.contains_key("23505"));
    assert_eq!(report.totals.notifications, 1);
    assert_eq!(report.totals.data_rows, 2);
}

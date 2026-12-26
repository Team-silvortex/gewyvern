use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub(crate) const BACKEND: &str =
    include_str!("../../../docs/fixtures/mysql-evidence-backend-synthetic.json");

#[derive(Deserialize)]
pub(crate) struct Trace {
    pub phase: u32,
    pub fault: u32,
    pub segments: u32,
    pub items: Vec<u32>,
}

pub(crate) fn traces() -> &'static [Trace; 5] {
    static TRACES: OnceLock<[Trace; 5]> = OnceLock::new();
    TRACES.get_or_init(|| {
        let output = crate::live_capture::test_memory::run(
            "mysql",
            include_str!("../../../ebpf/production/mysql.bpf.c"),
            include_str!("memory.c"),
        );
        let mut rows = serde_json::Deserializer::from_slice(&output).into_iter::<Trace>();
        let traces = std::array::from_fn(|_| rows.next().unwrap().unwrap());
        assert!(rows.next().is_none());
        traces
    })
}

#[test]
fn split_mysql_frames_preserve_null_and_empty_rows_without_searching_bytes() {
    let [backend, denied, more, partial, waiting] = traces();
    let input: Value = serde_json::from_str(BACKEND).unwrap();
    for (i, trace) in [backend, denied].iter().enumerate() {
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
    assert_eq!(more.fault, 3);
    assert_eq!(partial.phase, 5);
    assert_eq!((waiting.phase, waiting.segments), (0, 0));
    let report = crate::evidence::mysql::diagnose(BACKEND).unwrap();
    assert_eq!(report.totals.errors, 3);
    let b = report.totals.backend.unwrap();
    assert_eq!(b.authentication_errors, 1);
    assert_eq!(report.totals.errors_by_sqlstate["42000"], 1);
    assert_eq!((b.null_rows, b.empty_rows), (1, 1));
    assert_eq!(report.totals.rows, 4);
}

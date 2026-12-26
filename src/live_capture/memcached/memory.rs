use serde::Deserialize;
use std::sync::OnceLock;

pub(crate) const BACKEND: &str =
    include_str!("../../../docs/fixtures/memcached-evidence-backend-synthetic.json");

#[derive(Deserialize)]
pub(crate) struct Trace {
    pub pos: u32,
    pub left: u32,
    pub stat_entries: u32,
    pub segments: u32,
    pub peak: u32,
    pub items: Vec<(u8, u16, u8, u32)>,
}

pub(crate) fn traces() -> &'static [Trace; 4] {
    static TRACES: OnceLock<[Trace; 4]> = OnceLock::new();
    TRACES.get_or_init(|| {
        let output = crate::live_capture::test_memory::run(
            "memcached",
            include_str!("../../../ebpf/production/memcached.bpf.c"),
            include_str!("memory.c"),
        );
        let mut rows = serde_json::Deserializer::from_slice(&output).into_iter::<Trace>();
        let traces = std::array::from_fn(|_| rows.next().unwrap().unwrap());
        assert!(rows.next().is_none());
        traces
    })
}

#[test]
fn split_frames_preserve_reply_metadata_and_stat_boundaries() {
    let [full, empty, partial, stat] = traces();
    let report = crate::evidence::memcached::diagnose(BACKEND).unwrap();
    let row = &report.observations[0];
    assert_eq!(full.items.len(), row.replies.len());
    for (&(op, status, key, size), event) in full.items.iter().zip(&row.replies) {
        assert_eq!(
            super::Reply::from_item(op, status, key, size),
            Some(event.reply)
        );
    }
    assert_eq!(row.server_payload_segments, Some(full.segments));
    assert_eq!(row.max_replies_per_segment, Some(full.peak));
    assert!(empty.items.is_empty());
    assert_eq!((partial.left, partial.items.len()), (1, 9));
    assert_eq!((stat.pos, stat.left, stat.stat_entries), (0, 0, 2));
}

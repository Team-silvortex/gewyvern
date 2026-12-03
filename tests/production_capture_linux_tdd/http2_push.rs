use super::padding_wire::frame;
use super::*;

fn promise(parent: u32, child: u32) -> Value {
    json!({"type":"push_promise","parent_stream_id":parent,"promised_stream_id":child})
}

#[test]
#[ignore = "Linux root/BPF, Node and python3-h2; GEWY_H2_PUSH_OUT=new-directory"]
fn push_interop() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_PUSH_OUT").unwrap());
    let (report, peer) = exchange(&dir, true, "push", "push-server", "push-client");
    assert_eq!(
        peer,
        json!({"promises":[[1,2],[1,4]],"cancelled":2,"ended":[1,4]})
    );
    let row = &report["connections"][0];
    assert_eq!(
        row["client"]["events"],
        json!([{"type":"rst_stream","stream_id":2,"error_code":8}])
    );
    let server = &row["server"];
    assert_eq!(server["continued_header_blocks"], 1);
    assert_eq!(server["padded_frames"]["push_promise"], 1);
    let events = server["events"].as_array().unwrap();
    assert!(events.len() >= 5, "{events:?}");
    assert_eq!(&events[..2], &[promise(1, 2), promise(1, 4)]);
    for id in [1, 4] {
        assert!(events[2..4].contains(&json!({"type":"end_stream","frame":"data","stream_id":id})));
    }
    assert!(
        events[4..]
            .iter()
            .all(|v| *v == json!({"type":"goaway","last_stream_id":1,"error_code":0}))
    );
}

pub(super) fn cases() -> Vec<WireCase> {
    let settings = frame(4, 0, 0, &[]);
    let wire = |frames: &[&[u8]]| [settings.as_slice(), &frames.concat()].concat();
    let p = frame(5, 4, 1, &[0, 0, 0, 2, 0x82]);
    // Reserved stream-ID bit and unused END_STREAM flag are not stream outcomes.
    let open = frame(5, 9, 1, &[2, 0x80, 0, 0, 4, 0, 0]);
    let tail = frame(9, 4, 1, &[0x82]);
    let padded = json!({"padded_frames":{"headers":0,"data":0,"push_promise":1},"continued_header_blocks":1});
    let d = frame(0, 1, 4, b"x");
    let mut cases = vec![(
        wire(&[&p, &open, &tail, &d]),
        "framed",
        json!([
        promise(1,2),promise(1,4),{"type":"end_stream","frame":"data","stream_id":4}]),
        padded,
    )];
    for bad in [
        frame(5, 4, 0, &[0, 0, 0, 4]),
        frame(5, 4, 2, &[0, 0, 0, 4]),
        frame(5, 4, 1, &[0x80, 0, 0, 0]),
        frame(5, 4, 1, &[0, 0, 0, 3]),
        p.clone(),
        frame(5, 4, 1, &[0, 0, 0]),
        frame(5, 12, 1, &[1, 0, 0, 0, 4]),
    ] {
        cases.push((wire(&[&p, &bad]), "malformed_frame", json!([]), json!({})));
    }
    let later = frame(5, 4, 1, &[0, 0, 0, 8]);
    let wrong_stream = frame(9, 4, 4, &[0x82]);
    let interleaved = frame(6, 0, 0, &[0; 8]);
    for bytes in [
        wire(&[&later, &p]),
        wire(&[&open, &wrong_stream]),
        wire(&[&open, &interleaved]),
    ] {
        cases.push((bytes, "malformed_frame", json!([]), json!({})));
    }
    for bytes in [
        wire(&[&p[..12]]),
        wire(&[&open[..open.len() - 1]]),
        wire(&[&open]),
        wire(&[&open, &tail[..9]]),
    ] {
        cases.push((bytes, "partial_frame", json!([]), json!({})));
    }
    let mut full = settings;
    let mut expected = Vec::new();
    for child in (2..48).step_by(2) {
        full.extend(frame(5, 4, 1, &[0, 0, 0, child, 0x82]));
        expected.push(promise(1, u32::from(child)));
    }
    full.extend(frame(5, 0, 1, &[0, 0, 0, 48]));
    full.extend(tail);
    expected.push(promise(1, 48));
    cases.push((
        full.clone(),
        "framed",
        Value::Array(expected),
        json!({"continued_header_blocks":1}),
    ));
    full.extend(frame(5, 4, 1, &[0, 0, 0, 50, 0x82]));
    cases.push((full, "limit_reached", json!([]), json!({})));
    cases
}

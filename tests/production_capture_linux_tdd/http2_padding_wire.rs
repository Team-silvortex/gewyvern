use super::*;

pub(super) fn frame(kind: u8, flags: u8, stream: u8, body: &[u8]) -> Vec<u8> {
    let n = u16::try_from(body.len()).unwrap().to_be_bytes();
    let mut bytes = vec![0, n[0], n[1], kind, flags, 0, 0, 0, stream];
    bytes.extend_from_slice(body);
    bytes
}

pub(super) fn cases() -> Vec<WireCase> {
    let settings = frame(4, 0, 0, &[]);
    let goaway = frame(7, 0, 0, &[0, 0, 0, 3, 0, 0, 0, 0]);
    let go = json!({"type":"goaway","last_stream_id":3,"error_code":0});
    let headers_end = json!({"type":"end_stream","frame":"headers","stream_id":3});
    let data_end = json!({"type":"end_stream","frame":"data","stream_id":3});
    let wire = |frames: &[&[u8]]| [settings.as_slice(), &frames.concat()].concat();
    let zero = frame(1, 13, 3, &[0, 0x88]);
    let start = frame(1, 12, 3, &[0, 0x88]);
    // No application data: all 255 bytes following the length byte are padding.
    let mut max_pad = vec![0; 256];
    max_pad[0] = 255;
    let data = frame(0, 9, 3, &max_pad);
    let open = frame(1, 9, 3, &[1, 0x88, 0, 0]);
    let tail = frame(9, 4, 3, &[1, b'x', 1, b'y']);
    let counts = |data| json!({"padded_frames":{"headers":1,"data":data}});
    let mut cases = vec![
        (
            wire(&[&zero, &goaway]),
            "framed",
            json!([headers_end, go]),
            counts(0),
        ),
        (
            wire(&[&start, &data, &goaway]),
            "framed",
            json!([data_end, go]),
            counts(1),
        ),
        (
            wire(&[&open, &tail, &goaway]),
            "framed",
            json!([headers_end, go]),
            json!({"continued_header_blocks":1,"padded_frames":{"headers":1,"data":0}}),
        ),
    ];
    // Exercise every slot in the compact tag and value arrays, including a DATA tag of zero.
    let mut full = settings.clone();
    let mut expected = Vec::new();
    for stream in (1..47).step_by(2) {
        full.extend(frame(1, 5, stream, &[0x88]));
        expected.push(json!({"type":"end_stream","frame":"headers","stream_id":stream}));
    }
    full.extend(frame(1, 4, 47, &[0x88]));
    full.extend(frame(0, 9, 47, &[1, b'x', 0]));
    expected.push(json!({"type":"end_stream","frame":"data","stream_id":47}));
    cases.push((
        full,
        "framed",
        Value::Array(expected),
        json!({"padded_frames":{"headers":0,"data":1}}),
    ));
    let prefix = frame(1, 13, 1, &[0, 0x88]);
    for (kind, flags) in [(0, 9), (1, 13)] {
        for payload in [&[][..], &[1][..], &[255, 0][..]] {
            let bad = frame(kind, flags, 3, payload);
            cases.push((
                wire(&[&prefix, &bad, &goaway]),
                "malformed_frame",
                json!([]),
                json!({}),
            ));
        }
        let padded = frame(kind, flags, 3, &[2, 0x88, 0, 0]);
        for cut in [9, padded.len() - 1] {
            cases.push((
                wire(&[&prefix, &padded[..cut]]),
                "partial_frame",
                json!([]),
                json!({}),
            ));
        }
    }
    cases
}

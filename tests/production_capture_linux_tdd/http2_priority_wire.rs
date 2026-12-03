use super::padding_wire::frame;
use super::*;

pub(super) fn cases() -> Vec<WireCase> {
    let settings = frame(4, 0, 0, &[]);
    let wire = |frames: &[&[u8]]| [settings.as_slice(), &frames.concat()].concat();
    let inline = frame(1, 0x25, 3, &[0x80, 0, 0, 1, 255, 0x88]);
    let goaway = frame(7, 0, 0, &[0, 0, 0, 3, 0, 0, 0, 0]);
    let go = json!({"type":"goaway","last_stream_id":3,"error_code":0});
    let headers = json!({"type":"end_stream","frame":"headers","stream_id":3});
    // Exactly six prefix bytes plus two padding bytes: no fragment in the opening HEADERS.
    let open = frame(1, 0x29, 3, &[2, 0, 0, 0, 0, 0, 0, 0]);
    let tail = frame(9, 4, 3, &[0x88]);
    let separate = frame(2, 0, 3, &[0, 0, 0, 0, 0]);
    let plain = frame(1, 4, 3, &[0x88]);
    let padded = frame(1, 0x2c, 3, &[0, 0x80, 0, 0, 1, 0, 0x88]);
    let data = frame(0, 0x21, 3, b"x"); // 0x20 has no priority meaning on DATA.
    let mut cases = vec![
        (
            wire(&[&inline, &goaway]),
            "framed",
            json!([headers, go]),
            json!({"priority_headers":1}),
        ),
        (
            wire(&[&open, &tail, &goaway]),
            "framed",
            json!([headers, go]),
            json!({
                "priority_headers":1,"padded_frames":{"data":0,"headers":1},"continued_header_blocks":1
            }),
        ),
        (
            wire(&[&plain, &separate, &data, &goaway]),
            "framed",
            json!([
            {"type":"end_stream","frame":"data","stream_id":3},go]),
            json!({}),
        ),
        (
            wire(&[&padded, &separate, &data]),
            "framed",
            json!([
            {"type":"end_stream","frame":"data","stream_id":3}]),
            json!({
                "priority_headers":1,"padded_frames":{"data":0,"headers":1}
            }),
        ),
    ];
    let prefix = frame(1, 0x25, 1, &[0, 0, 0, 0, 0, 0x88]);
    for bad in [
        frame(1, 0x25, 3, &[0; 4]),                // No room for the weight.
        frame(1, 0x2d, 3, &[0; 5]),                // Pad Length leaves only four priority bytes.
        frame(1, 0x2d, 3, &[2, 0, 0, 0, 0, 0, 0]), // Padding would overlap the priority prefix.
    ] {
        cases.push((
            wire(&[&prefix, &bad, &goaway]),
            "malformed_frame",
            json!([]),
            json!({}),
        ));
    }
    for partial in [&inline[..13], &open[..open.len() - 1], &open[..]] {
        cases.push((
            wire(&[&prefix, partial]),
            "partial_frame",
            json!([]),
            json!({}),
        ));
    }
    cases
}

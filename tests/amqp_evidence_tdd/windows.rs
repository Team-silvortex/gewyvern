use super::*;

fn mixed() -> String {
    let mut row = vec![on(1, subscribe(0, false))];
    for i in 1..=126 {
        row.push(on(1, publish(i)));
        row.push(on(1, delivery(0, i)));
    }
    row.push(on(1, ack("broker", 80, false)));
    row.push(on(1, nack("broker", 126, true, true)));
    row.push(on(1, nack("client", 0, true, true)));
    rows(vec![row; 64]).to_string()
}

fn multiplex() -> String {
    let mut row = Vec::new();
    for channel in 1..=128 {
        row.push(on(channel, publish(1)));
    }
    for channel in (1..=128).rev() {
        row.push(on(channel, ack("broker", 1, false)));
    }
    rows(vec![row; 64]).to_string()
}

#[test]
fn full_windows_settle_the_two_lanes_independently() {
    let r = read(&mixed());
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.connections, 64);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.confirmed, s.publish_nacked, s.delivery_nacked),
        (64, 125 * 64, 126 * 64)
    );
    assert_eq!(s.requeue_requested, 126 * 64);
    assert_eq!(s.no_wait, 64);
    for (i, row) in r.observations.iter().enumerate() {
        let e = &row.events;
        assert_eq!(e.len(), 256);
        assert_eq!(e[253].request_indexes, [i * 253 + 159]);
        assert_eq!(e[254].request_indexes.len(), 125);
        assert_eq!(e[255].request_indexes.len(), 126);
        assert_eq!(e[255].request_indexes.last(), Some(&(i * 253 + 252)));
    }
}

#[test]
fn same_sequence_on_8192_independent_channels_is_not_a_duplicate() {
    let r = read(&multiplex());
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.channel_lifetimes, s.confirmed), (8192, 8192));
    for (i, req) in s.requests.iter().enumerate() {
        assert_eq!(req.request_at.connection_index, i / 128);
        assert_eq!(req.response_event_index, Some(255 - i % 128));
    }
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (name, text) in [
        ("channels", sample!("channels").to_owned()),
        ("mixed", mixed()),
        ("multiplex", multiplex()),
    ] {
        let read = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&text)).unwrap(),
            ))
        };
        read();
        let mut times = [0; 21];
        for t in &mut times {
            let start = std::time::Instant::now();
            read();
            *t = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{name} bytes={} median_ns={}", text.len(), times[10]);
    }
}

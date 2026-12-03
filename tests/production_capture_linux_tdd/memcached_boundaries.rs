//! Controlled peers, not real-server evidence. An acknowledgement after each
//! read forces the selected stream boundaries independently of TCP timing.
use super::*;

fn chunks(case: &str) -> Vec<Vec<u8>> {
    let mut noop = vec![0; 24];
    noop[..2].copy_from_slice(&[0x81, 10]);
    let mut get = vec![0; 24];
    get[0] = 0x81;
    get[4] = 4;
    get[11] = 28;
    get.extend([0; 4]);
    get.extend_from_slice(&noop);
    let mut counter = vec![0; 32];
    counter[..2].copy_from_slice(&[0x81, 5]);
    counter[11] = 8;
    // A body resembling the start of another response must never be parsed.
    counter[24..].copy_from_slice(&[0x81, 6, 0, 0, 0, 0, 0, 1]);
    match case {
        "control-quitq-error-split" => {
            let mut error = noop.clone();
            error[1] = 0x17;
            error[7] = 4;
            error[11] = 24;
            error.extend_from_slice(&noop); // Error text can resemble an entire reply.
            vec![
                error[..21].to_vec(),
                error[21..31].to_vec(),
                [&error[31..], &noop].concat(),
            ]
        }
        "control-quit-partial" => {
            let mut quit = noop[..23].to_vec();
            quit[1] = 7;
            vec![noop, quit]
        }
        "control-quit-body" => {
            let mut quit = noop.clone();
            quit[1] = 7;
            quit[11] = 1;
            quit.push(0);
            vec![noop, quit]
        }
        "control-unsupported" => {
            noop[1] = 0x1b; // VERBOSITY remains outside the supported subset.
            vec![noop]
        }
        case if case.starts_with("control-stat-") => stat_chunks(case, &noop),
        "control-flushq-error-split" => {
            let mut err = noop.clone();
            err[1] = 0x18;
            err[7] = 0x20;
            err[11] = 24;
            err.extend_from_slice(&noop);
            vec![err[..28].to_vec(), [&err[28..], &noop].concat()]
        }
        "control-flush-body" => {
            let mut bad = noop.clone();
            bad[1] = 0x08;
            bad[11] = 1;
            bad.push(0);
            vec![noop, bad]
        }
        "control-gatq-split" => {
            get[1] = 0x1e;
            vec![
                get[..26].to_vec(),
                get[26..39].to_vec(),
                [&get[39..], &noop].concat(),
            ]
        }
        "control-gatq-partial" => {
            get[1] = 0x1e;
            vec![noop, get[..get.len() - 1].to_vec()]
        }
        "control-gat-flags" => {
            get[1] = 0x1d;
            get[4] = 0;
            vec![noop, get]
        }
        "control-touch-value" => {
            get[1] = 0x1c;
            vec![noop, get]
        }
        "control-getk-split" => {
            get[1] = 0x0d;
            get[3] = 8;
            vec![
                get[..3].to_vec(),
                get[3..30].to_vec(),
                get[30..40].to_vec(),
                [&get[40..], &noop].concat(),
            ]
        }
        "control-getk-short"
        | "control-getk-wide"
        | "control-getk-no-key"
        | "control-getk-miss-shape"
        | "control-getk-partial" => {
            get[1] = 0x0c;
            match case {
                "control-getk-short" => get[3] = 25, // Flags + key exceeds the 28-byte body.
                "control-getk-wide" => get[2..4].copy_from_slice(&257u16.to_be_bytes()),
                "control-getk-no-key" => (),
                "control-getk-miss-shape" => {
                    get[7] = 1;
                    get[4] = 0;
                    get[3] = 8;
                }
                _ => {
                    get[3] = 8;
                    get.truncate(31);
                }
            }
            vec![noop, get]
        }
        "control-quiet-concat-partial" => {
            let mut err = noop.clone();
            err[1] = 0x19;
            err[7] = 5;
            err[11] = 8;
            err.extend([0x81, 0x1a]); // Only part of the declared error body arrives.
            vec![noop, err]
        }
        "control-quiet-mutation-split" => {
            let mut error = noop.clone();
            error[1] = 0x12;
            error[7] = 2;
            error[11] = noop.len() as u8;
            error.extend_from_slice(&noop); // Error body looks exactly like a valid reply.
            let mut deleted = noop.clone();
            deleted[1] = 0x14;
            vec![
                error[..29].to_vec(),
                [&error[29..], &deleted, &noop].concat(),
            ]
        }
        "control-quiet-mutation-length" => {
            let mut stored = noop.clone();
            stored[1] = 0x13;
            stored[11] = 1;
            stored.push(0);
            vec![noop, stored]
        }
        "control-quiet-counter-split" => {
            let mut error = counter.clone();
            error[1] = 0x16;
            error[7] = 6;
            counter[1] = 0x15; // A synthetic peer explicitly returned a success frame.
            vec![
                error[..28].to_vec(),
                [&error[28..], &counter, &noop].concat(),
            ]
        }
        "control-quiet-counter-length" => {
            counter[1] = 0x16;
            counter[11] = 0;
            vec![noop, counter[..24].to_vec()]
        }
        "control-counter-split" => vec![counter[..27].to_vec(), [&counter[27..], &noop].concat()],
        "control-counter-partial" => vec![noop, counter[..31].to_vec()],
        "control-counter-length" => {
            counter[11] = 7;
            vec![noop, counter[..31].to_vec()]
        }
        "control-counter-extras" => {
            counter[4] = 4;
            vec![noop, counter]
        }
        "control-split" => vec![
            noop.clone(),
            get[..1].to_vec(),
            get[1..10].to_vec(),
            get[10..22].to_vec(),
            get[22..31].to_vec(),
            [&get[31..], &noop].concat(),
        ],
        "control-header" => vec![noop, get[..19].to_vec()],
        "control-body" => vec![noop, get[..get.len() - 1].to_vec()],
        "control-flags" => {
            get[4] = 0;
            vec![noop, get]
        }
        _ => panic!("unknown control"),
    }
}
fn stat_chunks(case: &str, noop: &[u8]) -> Vec<Vec<u8>> {
    let mut end = noop.to_vec();
    end[1] = 0x10;
    end[12..16].copy_from_slice(&0x81654321u32.to_be_bytes());
    let mut entry = end.clone();
    entry[3] = 12;
    entry[11] = 12;
    entry.extend(b"PRIVATE_STAT"); // A nonempty key with an empty value is still an entry.
    match case {
        "control-stat-split" => {
            let mut second = entry.clone();
            second[11] += 24;
            second.extend(noop); // A stat value resembling a valid response header.
            vec![
                entry[..13].to_vec(),
                [&entry[13..], &second[..15]].concat(),
                [&second[15..], &end[..10]].concat(),
                end[10..23].to_vec(),
                [&end[23..], noop].concat(),
            ]
        }
        "control-stat-no-end" => vec![entry],
        "control-stat-wrong-id" | "control-stat-wrong-id-split" => {
            end[15] ^= 1;
            if case.ends_with("-split") {
                vec![entry, end[..14].to_vec(), end[14..].to_vec()]
            } else {
                vec![entry, end]
            }
        }
        "control-stat-interrupted" => vec![entry, noop.to_vec()],
        "control-stat-bad-end" => {
            end[11] = 1;
            end.push(0);
            vec![entry, end]
        }
        "control-stat-at-limit" | "control-stat-limit" => {
            let mut chunks = vec![entry.repeat(64); 64];
            chunks.push(if case == "control-stat-at-limit" {
                end
            } else {
                entry
            });
            chunks
        }
        _ => unreachable!(),
    }
}
pub(super) fn receive(s: &mut TcpStream, dir: &Path, case: &str) {
    for (i, expected) in chunks(case).iter().enumerate() {
        let mut buf = vec![0; expected.len()];
        s.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, expected);
        fs::write(dir.join(format!("ack-{i}")), []).unwrap();
    }
    assert_eq!(s.read(&mut [0]).unwrap(), 0);
}
pub(super) fn send(listener: TcpListener, dir: &Path, case: &str) {
    listener.set_nonblocking(true).unwrap();
    let mut conn = None;
    until(|| {
        conn = listener.accept().ok();
        conn.is_some()
    });
    let mut s = conn.unwrap().0;
    s.set_nodelay(true).unwrap();
    for (i, chunk) in chunks(case).iter().enumerate() {
        s.write_all(chunk).unwrap();
        until(|| dir.join(format!("ack-{i}")).is_file());
    }
    s.shutdown(std::net::Shutdown::Write).unwrap();
}

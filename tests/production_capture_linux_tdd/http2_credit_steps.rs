//! Fixed interop transcripts for HTTP/2 flow control. Only the real h2 peer
//! decides whether a DATA write succeeds and what the receiver observes.
use serde::Serialize;

#[derive(Serialize)]
#[serde(untagged)]
enum Body {
    Pattern(u16),
    Text(&'static str),
}

#[derive(Serialize)]
#[serde(tag = "op", content = "arg", rename_all = "snake_case")]
enum Step {
    Settings(u32),
    WaitSettings(u32),
    Open(u32),
    Request(u32),
    Headers(u32, Option<u32>),
    Response(u32),
    Send(u32, Body, Option<u8>, bool),
    Receive(u32, Body),
    Sample(&'static str),
    Grant(u32, u32),
    WaitGrant(u32, u32),
    Ping(&'static str),
    WaitPing(&'static str),
    WaitAck(&'static str),
    End(u32),
}

use Step::*;

pub(super) fn plan(role: &str) -> Option<String> {
    let (case, side) = role.rsplit_once('-')?;
    let initial = match case {
        "empty-end" => 16,
        "pad-credit" => 0,
        "pad-conn" => 70000,
        "initial" | "regrow" => 32,
        _ => return None,
    };
    let resizing = matches!(case, "initial" | "regrow");
    let mut steps = match side {
        "client" => {
            let mut v = vec![Settings(initial), Open(1)];
            if resizing {
                v.push(Open(3));
            }
            v.extend([WaitSettings(65535), Response(1)]);
            v
        }
        "server" => vec![
            WaitSettings(65535),
            WaitSettings(initial),
            Request(1),
            End(1),
        ],
        _ => return None,
    };
    let send = |n, pad, end| Send(1, Body::Pattern(n), pad, end);
    let receive = |n| Receive(1, Body::Pattern(n));
    steps.extend(match (case, side) {
        ("empty-end", "server") => vec![
            Headers(1, None),
            send(16, None, false),
            WaitPing("consumed"),
            send(1, None, false),
            send(0, None, true),
        ],
        ("empty-end", "client") => vec![
            receive(16),
            Ping("consumed"),
            WaitAck("consumed"),
            receive(0),
        ],
        ("pad-credit", "server") => vec![
            Headers(1, Some(0)),
            send(0, Some(0), false),
            Ping("shortone"),
            WaitAck("shortone"),
            WaitGrant(1, 1),
            send(0, Some(0), false),
            WaitGrant(1, 255),
            send(0, Some(255), true),
            Ping("lastbyte"),
            WaitAck("lastbyte"),
            WaitGrant(1, 1),
            send(0, Some(255), true),
        ],
        ("pad-credit", "client") => vec![
            WaitPing("shortone"),
            Grant(1, 1),
            receive(0),
            Grant(1, 255),
            WaitPing("lastbyte"),
            Grant(1, 1),
            receive(0),
        ],
        ("pad-conn", "server") => vec![
            Headers(1, Some(65280)),
            send(16384, None, false),
            send(16384, None, false),
            send(16384, None, false),
            send(16128, None, false),
            send(0, Some(255), true),
            Ping("stream17"),
            WaitAck("stream17"),
            WaitGrant(1, 17),
            send(0, Some(255), true),
            Ping("connplus"),
            WaitAck("connplus"),
            WaitGrant(0, 1),
            send(0, Some(255), true),
        ],
        ("pad-conn", "client") => vec![
            receive(16384),
            receive(16384),
            receive(16384),
            receive(16128),
            WaitPing("stream17"),
            Grant(1, 17),
            WaitPing("connplus"),
            Grant(0, 1),
            receive(0),
        ],
        ("initial" | "regrow", _) => resizing_steps(case == "regrow", side == "client"),
        _ => unreachable!(),
    });
    let done = if resizing { "all-done" } else { "finished" };
    if side == "client" {
        if !resizing {
            steps.push(End(1));
        }
        steps.extend([Ping(done), WaitAck(done)]);
    } else {
        steps.push(WaitPing(done));
    }
    Some(serde_json::to_string(&steps).unwrap())
}

fn resizing_steps(regrow: bool, client: bool) -> Vec<Step> {
    const FIRST: &str = "private-h2-initial-value";
    let send = |id, body, end| Send(id, Body::Text(body), None, end);
    let recv = |id, body| Receive(id, Body::Text(body));
    if client {
        let mut steps = vec![
            Response(3),
            recv(1, FIRST),
            Settings(10),
            recv(3, "sibling"),
        ];
        if regrow {
            steps.extend([
                Settings(23),
                WaitPing("openfive"),
                Open(5),
                Response(5),
                recv(5, "hi"),
                Settings(24),
                WaitPing("now-zero"),
                Settings(25),
            ]);
        } else {
            steps.extend([
                Grant(1, 13),
                WaitPing("negative"),
                Grant(1, 1),
                WaitPing("now-zero"),
                Grant(1, 1),
            ]);
        }
        steps.extend([recv(1, "x"), End(1)]);
        if regrow {
            steps.extend([
                recv(3, "333333333333333333"),
                End(3),
                recv(5, "55555555555555555555555"),
                End(5),
            ]);
        } else {
            steps.extend([recv(3, "end"), End(3)]);
        }
        return steps;
    }

    let probe = || send(1, "x", false);
    let mut steps = vec![
        Headers(1, None),
        Request(3),
        End(3),
        Headers(3, None),
        Sample("opened"),
        send(1, FIRST, false),
        Sample("before_shrink"),
        WaitSettings(10),
        Sample("10"),
        probe(),
        send(3, "sibling", false),
        Sample("spent_3"),
    ];
    if regrow {
        steps.extend([
            WaitSettings(23),
            Sample("23"),
            probe(),
            Ping("openfive"),
            WaitAck("openfive"),
            Request(5),
            End(5),
            Headers(5, None),
            Sample("open_5"),
            send(5, "hi", false),
            Sample("spent_5"),
            WaitSettings(24),
            Sample("24"),
            probe(),
            Ping("now-zero"),
            WaitAck("now-zero"),
            WaitSettings(25),
            Sample("25"),
            send(1, "x", true),
            send(3, "333333333333333333", true),
            send(5, "55555555555555555555555", true),
        ]);
    } else {
        steps.extend([
            WaitGrant(1, 13),
            Sample("grant_13"),
            probe(),
            Ping("negative"),
            WaitAck("negative"),
            WaitGrant(1, 1),
            Sample("grant_14"),
            probe(),
            Ping("now-zero"),
            WaitAck("now-zero"),
            WaitGrant(1, 1),
            Sample("grant_15"),
            send(1, "x", true),
            send(3, "end", true),
        ]);
    }
    steps
}

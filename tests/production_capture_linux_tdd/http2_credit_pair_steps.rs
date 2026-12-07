use super::{Body, Step, Step::*};

pub(super) fn stream_credit(client: bool) -> Vec<Step> {
    const FIRST: Body = Body::Text("private-h2-first");
    const SIDE: Body = Body::Text("side");
    const FINISH_SIDE: Body = Body::Text("private-h2-side");
    const RESUME: Body = Body::Text("resumed!!");
    if client {
        vec![
            Receive(1, FIRST),
            Receive(3, SIDE),
            Grant(0, 37),
            Grant(3, 5),
            Ping("sideonly"),
            WaitAck("sideonly"),
            Receive(3, FINISH_SIDE),
            End(3),
            Grant(1, 9),
            Receive(1, RESUME),
            End(1),
        ]
    } else {
        vec![
            Send(1, FIRST, None, false),
            Sample("stalled"),
            Send(1, Body::Text("x"), None, false),
            Send(3, SIDE, Some(1), false),
            WaitGrant(0, 37),
            WaitGrant(3, 5),
            WaitPing("sideonly"),
            Sample("sibling_granted"),
            Send(3, FINISH_SIDE, None, true),
            Send(1, Body::Text("x"), None, false),
            WaitGrant(1, 9),
            Send(1, RESUME, None, true),
        ]
    }
}

pub(super) fn connection_credit(client: bool) -> Vec<Step> {
    let mut steps: Vec<_> = [(1, 16384), (3, 16384), (1, 16384), (3, 16383)]
        .into_iter()
        .map(|(sid, octets)| {
            let body = Body::Repeat {
                pattern: "private-h2-connection-window",
                octets,
            };
            if client {
                Receive(sid, body)
            } else {
                Send(sid, body, None, false)
            }
        })
        .collect();
    if client {
        steps.extend([
            Grant(1, 19),
            WaitPing("zero-ack"),
            Grant(0, 13),
            Receive(1, Body::Text("first")),
            End(1),
            Receive(3, Body::Text("finished")),
            End(3),
        ]);
    } else {
        steps.extend([
            Sample("exhausted"),
            WaitGrant(1, 19),
            Sample("stream_only"),
            Send(1, Body::Text("x"), None, false),
            Send(3, Body::Text("x"), None, false),
            Sample("refused"),
            Ping("zero-ack"),
            WaitAck("zero-ack"),
            WaitGrant(0, 13),
            Sample("connection_grant"),
            Send(1, Body::Text("first"), None, true),
            Send(3, Body::Text("finished"), None, true),
        ]);
    }
    steps
}

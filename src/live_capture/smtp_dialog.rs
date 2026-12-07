use serde_json::{Value, json};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Line {
    pub end: u32,
    pub ack: u32,
    pub kind: u32,
}

const DATA: u32 = 1;
const NOOP: u32 = 2;
const RSET: u32 = 4;
const QUIT: u32 = 8;
const MAIL: u32 = 16;
const RCPT: u32 = 32;
const HELO: u32 = 64;
const EHLO: u32 = 128;
const DOT: u32 = 256;

fn failure(code: u32) -> Option<&'static str> {
    match code {
        400..=499 => Some("temporary_failure"),
        500..=599 => Some("permanent_failure"),
        _ => None,
    }
}

fn event(phase: &str, code: u32, result: &str) -> Value {
    json!({"phase":phase,"smtp_code":code,"result":result})
}

// A serial turn starts with an ACK exactly at the end of the preceding peer turn.
// Do not infer command/reply causality from independent per-direction timestamps.
pub(super) fn analyze(origin: u32, client: &[Line], server: &[Line]) -> (&'static str, Vec<Value>) {
    let mut commands = client.iter();
    let mut replies = server.iter();
    let Some(greeting) = replies.next() else {
        return ("awaiting_greeting", vec![]);
    };
    if greeting.kind != 220 || greeting.ack != origin {
        return ("unsupported_greeting", vec![]);
    }
    let mut peer_end = greeting.end;
    let mut events = Vec::new();
    let (mut mail, mut rcpt) = (false, false);
    while let Some(cmd) = commands.next() {
        if cmd.ack != peer_end {
            return ("ambiguous_turn", vec![]);
        }
        if !matches!(
            cmd.kind,
            DATA | NOOP | RSET | QUIT | MAIL | RCPT | HELO | EHLO
        ) {
            return ("unsupported_command", vec![]);
        }
        let Some(reply) = replies.next() else {
            return ("awaiting_command_reply", events);
        };
        if reply.ack != cmd.end {
            return ("ambiguous_turn", vec![]);
        }
        let code = reply.kind;
        let mut closing = code == 421;
        peer_end = reply.end;
        if cmd.kind == DATA && code == 354 && mail && rcpt {
            events.push(event("data_command", 354, "ready_for_body"));
            let dot = loop {
                let Some(line) = commands.next() else {
                    return ("awaiting_body_end", events);
                };
                if line.ack != peer_end {
                    return ("ambiguous_turn", vec![]);
                }
                if line.kind == DOT {
                    break line;
                }
            };
            let Some(last) = replies.next() else {
                return ("awaiting_final_reply", events);
            };
            if last.ack != dot.end {
                return ("ambiguous_turn", vec![]);
            }
            let result = if last.kind == 250 {
                "accepted"
            } else if let Some(reason) = failure(last.kind) {
                reason
            } else {
                return ("unexpected_reply", vec![]);
            };
            events.push(event("end_of_data", last.kind, result));
            closing = last.kind == 421;
            peer_end = last.end;
            mail = false;
            rcpt = false;
        } else if cmd.kind == DATA {
            let Some(result) = failure(code) else {
                return ("unexpected_reply", vec![]);
            };
            events.push(event("data_command", code, result));
        } else if failure(code).is_none() {
            match (cmd.kind, code) {
                (HELO | EHLO | RSET, 250) => {
                    mail = false;
                    rcpt = false;
                }
                (MAIL, 250) => {
                    mail = true;
                    rcpt = false;
                }
                (RCPT, 250..=252) if mail => rcpt = true,
                (NOOP, 250) => {}
                (QUIT, 221) if commands.len() == 0 && replies.len() == 0 => {}
                _ => return ("unexpected_reply", vec![]),
            }
        } else if cmd.kind == MAIL {
            mail = false;
            rcpt = false;
        }
        if closing && (commands.len() != 0 || replies.len() != 0) {
            return ("unexpected_after_close", vec![]);
        }
    }
    if replies.len() != 0 {
        return ("unmatched_reply", vec![]);
    }
    ("framed", events)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(turns: &[(u32, u32)]) -> (u32, Vec<Line>, Vec<Line>) {
        let origin = u32::MAX - 2;
        let mut c = origin;
        let mut s = 100;
        let mut client = Vec::new();
        let mut server = vec![Line {
            end: s,
            ack: c,
            kind: 220,
        }];
        for &(cmd, reply) in turns {
            c = c.wrapping_add(7);
            client.push(Line {
                end: c,
                ack: s,
                kind: cmd,
            });
            if reply != 0 {
                s += 11;
                server.push(Line {
                    end: s,
                    ack: c,
                    kind: reply,
                });
            }
        }
        (origin, client, server)
    }

    #[test]
    fn command_and_final_replies_require_causal_boundaries_even_across_wrap() {
        let (origin, c, s) = script(&[
            (MAIL, 250),
            (RCPT, 250),
            (DATA, 354),
            (DATA, 0),
            (DOT, 451),
            (NOOP, 250),
        ]);
        let answer = analyze(origin, &c, &s);
        assert_eq!(
            answer,
            (
                "framed",
                vec![
                    event("data_command", 354, "ready_for_body"),
                    event("end_of_data", 451, "temporary_failure")
                ]
            )
        );
        for ix in [1, 2, 3, 4, 5] {
            let mut wrong = s.clone();
            wrong[ix].ack = wrong[ix].ack.wrapping_sub(1);
            assert_eq!(analyze(origin, &c, &wrong), ("ambiguous_turn", vec![]));
        }
        let mut pipelined = c.clone();
        pipelined[5].ack = s[3].end;
        assert_eq!(analyze(origin, &pipelined, &s), ("ambiguous_turn", vec![]));
    }

    #[test]
    fn no_acceptance_without_envelope_and_post_dot_final() {
        for turns in [
            &[(DATA, 354), (DOT, 250)][..],
            &[(MAIL, 250), (RCPT, 550), (DATA, 354), (DOT, 250)],
            &[
                (MAIL, 250),
                (RCPT, 250),
                (RSET, 250),
                (DATA, 354),
                (DOT, 250),
            ],
            &[(MAIL, 250), (RCPT, 250), (DATA, 354), (DOT, 354)],
            &[
                (MAIL, 421),
                (MAIL, 250),
                (RCPT, 250),
                (DATA, 354),
                (DOT, 250),
            ],
            &[(0, 250), (MAIL, 250), (RCPT, 250), (DATA, 354), (DOT, 250)],
        ] {
            let (o, c, s) = script(turns);
            let (state, events) = analyze(o, &c, &s);
            assert_ne!(state, "framed");
            assert!(events.is_empty());
        }
    }
}

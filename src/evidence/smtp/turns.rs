use super::input::Trace;
use super::policy::Policy;
use super::{Frame, InputError, Issue, Links};
use gewyvern_evidence::framed::ordered::{self, Link, Wire};

pub(super) fn pair(
    row: &Trace,
    connection: usize,
    policy: &Policy,
) -> Result<Vec<Links>, InputError> {
    let mut links: Vec<_> = row.events.iter().map(|_| Links::default()).collect();
    ordered::pair(
        connection,
        &row.events,
        row.pipelining,
        |frame| {
            Some(match frame {
                Frame::Reply {
                    smtp_code,
                    reply_to,
                } => ordered::Frame::Reply {
                    to: reply_to,
                    code: smtp_code,
                    closes: policy.reply(smtp_code)? == Wire::Close,
                },
                Frame::Disconnect {} => ordered::Frame::Disconnect,
                _ => ordered::Frame::Command(policy.command(frame.stage()).wire),
            })
        },
        |frame, code| policy.raw(frame.stage(), Some(code)).wire,
        |link| match link {
            Link::Pair(command, reply) => {
                links[command].reply_event_index = Some(reply);
                links[reply].command_event_index = Some(command);
            }
            Link::Missing(i) => links[i].flag(Issue::MissingReply),
            Link::Unmatched(i) => links[i].flag(Issue::UnmatchedReply),
            Link::Mismatch(i) => links[i].flag(Issue::ReplyMismatch),
            Link::Ambiguous(i) => links[i].flag(Issue::AmbiguousTurn),
            Link::InBody(i) => links[i].flag(Issue::CommandInBody),
            Link::NoBody(i) => links[i].flag(Issue::MissingData),
            Link::AfterClose(i) => links[i].flag(Issue::AfterClose),
        },
    )?;
    Ok(links)
}

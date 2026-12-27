use super::policy::Stage;
use gewyvern_evidence::framed::MAX_EVENTS;
use gewyvern_evidence::machine;
use gewyvern_evidence::observations::{bounded, present};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Phase {
    DataCommand,
    EndOfData,
}

impl TryFrom<String> for Phase {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "data_command" => Ok(Self::DataCommand),
            "end_of_data" => Ok(Self::EndOfData),
            _ => Err("unknown SMTP phase"),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub phase: Phase,
    pub smtp_code: u16,
    pub result: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    #[serde(default)]
    pub pipelining: bool,
    #[serde(deserialize_with = "bounded::<_, _, MAX_EVENTS>")]
    pub events: Vec<Frame>,
}

machine::events! {
    /// One reply is complete, not a continuation line. EndOfData is the
    /// terminator; the body itself is never input.
    #[derive(Clone, Copy)]
    pub enum Frame => Stage {
        Mail {},
        Rcpt { recipient_index: u32 },
        Data {},
        EndOfData {},
        Rset {},
        Noop {},
        Quit {},
        Reply {
            smtp_code: u16,
            #[serde(skip_serializing_if = "Option::is_none")]
            reply_to: Option<usize> = optional,
        },
        Disconnect {},
    }
    internal { Finish, Summary }
    fields {
        recipient_index: u32 => "present::deserialize",
        smtp_code: u16 => "present::deserialize",
        reply_to: usize => "present::deserialize",
    }
}

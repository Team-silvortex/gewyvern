//! DATA boundaries are independent of message boundaries. Record only the
//! compressed flag and length when the fifth prefix octet becomes available.
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MessageHeader {
    pub compressed: bool,
    pub message_octets: u32,
}

#[derive(Debug, Serialize)]
pub struct Message {
    pub started_at: usize,
    pub header_at: usize,
    pub completed_at: usize,
    pub compressed: bool,
    pub message_octets: u32,
}

#[derive(Debug, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Partial {
    Prefix {
        started_at: usize,
        prefix_octets: u32,
    },
    Body {
        started_at: usize,
        header_at: usize,
        compressed: bool,
        message_octets: u32,
        received_octets: u32,
    },
}

#[derive(Debug, Default, Serialize)]
pub struct Messages {
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<Partial>,
}

#[derive(Debug, Default, Serialize)]
pub struct MessageTotals {
    pub completed: usize,
    pub compressed: usize,
    pub empty: usize,
    pub spanning_frames: usize,
    pub message_octets: u64,
    pub partial: usize,
}

impl MessageTotals {
    pub(super) fn add(&mut self, side: &Messages) {
        self.partial += usize::from(side.partial.is_some());
        self.completed += side.messages.len();
        for message in &side.messages {
            self.compressed += usize::from(message.compressed);
            self.empty += usize::from(message.message_octets == 0);
            self.spanning_frames += usize::from(message.started_at != message.completed_at);
            self.message_octets += u64::from(message.message_octets);
        }
    }
}

impl Messages {
    // The frame's data_octets exclude HTTP/2 padding. Each iteration consumes
    // at least one such octet. No allocation depends on the declared length.
    pub(super) fn consume(
        &mut self,
        at: usize,
        mut bytes: u32,
        headers: Vec<MessageHeader>,
    ) -> bool {
        let mut headers = headers.into_iter();
        while bytes != 0 {
            let in_progress = self.partial.take().unwrap_or(Partial::Prefix {
                started_at: at,
                prefix_octets: 0,
            });
            let (started_at, header_at, compressed, message_octets, received) = match in_progress {
                Partial::Prefix {
                    started_at,
                    prefix_octets,
                } => {
                    let n = bytes.min(5 - prefix_octets);
                    bytes -= n;
                    if prefix_octets + n < 5 {
                        self.partial = Some(Partial::Prefix {
                            started_at,
                            prefix_octets: prefix_octets + n,
                        });
                        break;
                    }
                    let Some(header) = headers.next() else {
                        return false;
                    };
                    (started_at, at, header.compressed, header.message_octets, 0)
                }
                Partial::Body {
                    started_at,
                    header_at,
                    compressed,
                    message_octets,
                    received_octets,
                } => (
                    started_at,
                    header_at,
                    compressed,
                    message_octets,
                    received_octets,
                ),
            };
            let n = bytes.min(message_octets - received);
            bytes -= n;
            if received + n < message_octets {
                self.partial = Some(Partial::Body {
                    started_at,
                    header_at,
                    compressed,
                    message_octets,
                    received_octets: received + n,
                });
                break;
            }
            self.messages.push(Message {
                started_at,
                header_at,
                completed_at: at,
                compressed,
                message_octets,
            });
        }
        headers.next().is_none()
    }
}

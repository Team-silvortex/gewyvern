//! The bounded, content-free reply shapes shared by the Linux observer and
//! the native saved-report reader. This is not a general RESP decoder.
use serde::Serialize;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
pub(super) mod memory;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    SimpleString,
    Error,
    Integer,
    BulkString {
        bytes: u32,
    },
    NullBulk,
    Array {
        elements: u32,
        error_frames: Option<u32>,
    },
    NullArray,
}

impl Reply {
    pub(crate) fn bulk(bytes: u32) -> Option<Self> {
        (bytes <= 16 * 1024 * 1024).then_some(Self::BulkString { bytes })
    }

    pub(crate) fn array(elements: u32, error_frames: Option<u32>) -> Option<Self> {
        // Each direct element may itself contain 128 error leaves. Reports
        // predating the leaf counter cannot establish that there were zero.
        (elements <= 128 && error_frames.is_none_or(|n| n <= elements * 128)).then_some(
            Self::Array {
                elements,
                error_frames,
            },
        )
    }

    #[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
    pub(crate) fn unpack(item: u32) -> Option<Self> {
        let size = item >> 4;
        match item & 15 {
            1 if size == 0 => Some(Self::SimpleString),
            2 if size == 0 => Some(Self::Error),
            3 if size == 0 => Some(Self::Integer),
            4 => Self::bulk(size),
            5 if size == 0 => Some(Self::NullBulk),
            6 => Self::array(size & 255, Some(size >> 8)),
            7 if size == 0 => Some(Self::NullArray),
            _ => None,
        }
    }

    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn accepts(self, command: &str) -> bool {
        match command {
            "GET" => matches!(self, Self::BulkString { .. } | Self::NullBulk | Self::Error),
            "AUTH" => matches!(self, Self::SimpleString | Self::Error),
            "PING" => matches!(
                self,
                Self::SimpleString | Self::BulkString { .. } | Self::Error
            ),
            "BLPOP" | "BRPOP" => matches!(
                self,
                Self::NullArray
                    | Self::Array {
                        elements: 2,
                        error_frames: Some(0)
                    }
                    | Self::Error
            ),
            _ => false,
        }
    }
}

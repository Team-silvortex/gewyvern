//! Classic binary reply metadata shared by the Linux map renderer and the
//! offline reader. No body bytes or identifiers enter this representation.
use serde::{Deserialize, Serialize};

// Keep the private discriminants in name order for sorted report maps.
// The explicit wire opcodes are independent of that order; 0x1b is absent.
macro_rules! operations {
    ($($op:ident = $code:literal => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize)]
        #[serde(field_identifier)]
        pub(crate) enum Code { $(#[serde(rename = $label)] $op,)+ }

        impl Operation {
            #[cfg(any(test, target_os = "linux", target_os = "macos"))]
            fn at(opcode: u8) -> Option<Self> {
                match opcode { $($code => Some(Self(Code::$op)),)+ _ => None }
            }

            pub fn name(self) -> &'static str {
                match self.0 { $(Code::$op => $label,)+ }
            }

            pub fn quiet(self) -> bool {
                match self.0 { $(Code::$op => $label.ends_with('q'),)+ }
            }
        }
    };
}

operations! {
    Add = 0x02 => "add", Addq = 0x12 => "addq",
    Append = 0x0e => "append", Appendq = 0x19 => "appendq",
    Decrement = 0x06 => "decrement", Decrementq = 0x16 => "decrementq",
    Delete = 0x04 => "delete", Deleteq = 0x14 => "deleteq",
    Flush = 0x08 => "flush", Flushq = 0x18 => "flushq",
    Gat = 0x1d => "gat", Gatq = 0x1e => "gatq",
    Get = 0x00 => "get", Getk = 0x0c => "getk", Getkq = 0x0d => "getkq", Getq = 0x09 => "getq",
    Increment = 0x05 => "increment", Incrementq = 0x15 => "incrementq",
    Noop = 0x0a => "noop",
    Prepend = 0x0f => "prepend", Prependq = 0x1a => "prependq",
    Quit = 0x07 => "quit", Quitq = 0x17 => "quitq",
    Replace = 0x03 => "replace", Replaceq = 0x13 => "replaceq",
    Set = 0x01 => "set", Setq = 0x11 => "setq",
    Stat = 0x10 => "stat", Touch = 0x1c => "touch", Version = 0x0b => "version",
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize)]
#[serde(transparent)]
pub struct Operation(Code);

impl Serialize for Operation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Operation {
    pub(crate) fn code(self) -> Code {
        self.0
    }

    pub fn read(self) -> bool {
        use Code::*;
        matches!(self.0, Get | Getq | Getk | Getkq | Gat | Gatq)
    }

    fn result(self, status: u16) -> &'static str {
        use Code::*;
        match (self.0, status) {
            (_, 0) if self.read() => "hit",
            (_, 1) if self.read() => "miss",
            (Stat, 0) => "complete",
            (Touch, 0) => "touched",
            (
                Set | Add | Replace | Append | Prepend | Setq | Addq | Replaceq | Appendq
                | Prependq,
                0,
            ) => "stored",
            (Delete | Deleteq, 0) => "deleted",
            (_, 0) => "ok",
            (Increment | Decrement | Incrementq | Decrementq, 6) => "non_numeric",
            (_, 1) => "not_found",
            (_, 2) => "key_exists",
            (_, 3) => "too_large",
            (_, 5) => "not_stored",
            _ => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Reply {
    pub operation: Operation,
    pub status: u16,
    pub result: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_bytes: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_bytes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<u32>,
}

impl Reply {
    pub(crate) fn checked(
        operation: Operation,
        status: u16,
        key_bytes: Option<u8>,
        value_bytes: Option<u32>,
        entries: Option<u32>,
    ) -> Option<Self> {
        let result = operation.result(status);
        let valid = match (result, key_bytes, value_bytes, entries) {
            ("hit", key, Some(bytes), None) => {
                let keyed = matches!(operation.0, Code::Getk | Code::Getkq);
                keyed == key.is_some()
                    && key.is_none_or(|n| (1..=250).contains(&n))
                    && bytes <= 16 * 1024 * 1024 - 4 - u32::from(key.unwrap_or(0))
            }
            ("complete", None, None, Some(0..=4096)) => true,
            ("hit" | "complete", ..) => false,
            (_, None, None, None) => true,
            _ => false,
        };
        valid.then_some(Self {
            operation,
            status,
            result,
            key_bytes,
            value_bytes,
            entries,
        })
    }

    pub fn is_error(&self) -> bool {
        self.status != 0 && self.result != "miss"
    }

    #[cfg(any(test, target_os = "linux", target_os = "macos"))]
    #[doc(hidden)]
    pub fn from_item(op: u8, status: u16, key: u8, size: u32) -> Option<Self> {
        let operation = Operation::at(op)?;
        // Only a completed STAT uses the map's size slot for an entry count.
        let count = operation.0 == Code::Stat && status == 0;
        let hit = operation.read() && status == 0;
        if !count && !hit && size != 0 {
            return None;
        }
        Self::checked(
            operation,
            status,
            (key != 0).then_some(key),
            hit.then_some(size),
            count.then_some(size),
        )
    }
}

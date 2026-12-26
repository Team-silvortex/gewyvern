//! Classic binary reply metadata shared by the Linux map renderer and the
//! offline reader. No body bytes or identifiers enter this representation.
use serde::{Deserialize, Serialize};

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
pub(super) mod memory;

// Indexed by opcode. 0x1b (VERBOSITY) is not an observed operation.
const NAMES: [&str; 31] = [
    "get",
    "set",
    "add",
    "replace",
    "delete",
    "increment",
    "decrement",
    "quit",
    "flush",
    "getq",
    "noop",
    "version",
    "getk",
    "getkq",
    "append",
    "prepend",
    "stat",
    "setq",
    "addq",
    "replaceq",
    "deleteq",
    "incrementq",
    "decrementq",
    "quitq",
    "flushq",
    "appendq",
    "prependq",
    "",
    "touch",
    "gat",
    "gatq",
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Operation(&'static str);

impl<'de> Deserialize<'de> for Operation {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(transparent)]
        struct Name<'a>(#[serde(borrow)] std::borrow::Cow<'a, str>);
        let Name(name) = Name::deserialize(d)?;
        NAMES
            .iter()
            .position(|&n| n == name)
            .and_then(Self::at)
            .ok_or_else(|| serde::de::Error::custom("unsupported Memcached operation"))
    }
}

impl Operation {
    fn at(index: usize) -> Option<Self> {
        NAMES
            .get(index)
            .copied()
            .filter(|s| !s.is_empty())
            .map(Self)
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn quiet(self) -> bool {
        self.0.ends_with('q')
    }

    pub fn read(self) -> bool {
        matches!(self.0, "get" | "getq" | "getk" | "getkq" | "gat" | "gatq")
    }

    fn result(self, status: u16) -> &'static str {
        match (self.0, status) {
            (_, 0) if self.read() => "hit",
            (_, 1) if self.read() => "miss",
            ("stat", 0) => "complete",
            ("touch", 0) => "touched",
            (
                "set" | "add" | "replace" | "append" | "prepend" | "setq" | "addq" | "replaceq"
                | "appendq" | "prependq",
                0,
            ) => "stored",
            ("delete" | "deleteq", 0) => "deleted",
            (_, 0) => "ok",
            ("increment" | "decrement" | "incrementq" | "decrementq", 6) => "non_numeric",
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
                let keyed = matches!(operation.0, "getk" | "getkq");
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

    #[cfg(any(test, target_os = "linux"))]
    pub(crate) fn from_item(op: u8, status: u16, key: u8, size: u32) -> Option<Self> {
        let operation = Operation::at(usize::from(op))?;
        // Only a completed STAT uses the map's size slot for an entry count.
        let count = op == 0x10 && status == 0;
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

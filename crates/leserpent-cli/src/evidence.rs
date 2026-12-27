//! Session selects registered runtime IDs, never arbitrary export URLs.
use super::{CliError, RemoteOptions, RemoteTrust, Revision, RuntimeId};
use leserpent_protocol::saved_evidence::{harness::Card, parse_cutoff};
use std::path::PathBuf;

pub const USAGE: &str = "leserpent [TRANSPORT] [--json] evidence compare-live RUNTIME[@REV] RUNTIME[@REV] [--peer-socket PATH | --peer-remote HTTPS_URL --peer-remote-ca PATH] [--since-ms UNIX_MS] [--lese-check RULE.lese] [--lese-harness timeline]\n  The peer defaults to the same daemon. A separate peer requires LESERPENT_PEER_IPC_TOKEN or LESERPENT_PEER_REMOTE_TOKEN.\n  Timeline: reported event spans and estimated B - A range when both running collectors supply clock samples. Time alone cannot establish causality. The read-only Harness does not repeat session reads.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub id: RuntimeId,
    pub revision: Option<Revision>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Peer {
    Socket(PathBuf),
    Remote(RemoteOptions),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveOptions {
    pub left: Selection,
    pub right: Selection,
    pub peer: Option<Peer>,
    pub since_ms: Option<u64>,
    pub rule: Option<String>,
    pub harness: Option<Card>,
}

fn usage() -> CliError {
    CliError::Usage(USAGE.into())
}

fn selection(value: &str) -> Result<Selection, CliError> {
    let (id, revision) = match value.split_once('@') {
        Some((id, rev)) => (
            id,
            Some(Revision(
                rev.parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && n.to_string() == rev)
                    .ok_or_else(usage)?,
            )),
        ),
        None => (value, None),
    };
    if id.starts_with("--") {
        return Err(usage());
    }
    Ok(Selection {
        id: RuntimeId::new(id).map_err(|_| usage())?,
        revision,
    })
}

pub(super) fn parse(mut args: impl Iterator<Item = String>) -> Result<LiveOptions, CliError> {
    if args.next().as_deref() != Some("compare-live") {
        return Err(usage());
    }
    let left = selection(&args.next().ok_or_else(usage)?)?;
    let right = selection(&args.next().ok_or_else(usage)?)?;
    let (mut socket, mut remote, mut ca, mut since_ms, mut rule) = (None, None, None, None, None);
    let mut harness = None;
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|v| !v.is_empty() && !v.starts_with("--"))
            .ok_or_else(usage)?;
        match flag.as_str() {
            "--peer-socket" if socket.is_none() => socket = Some(PathBuf::from(value)),
            "--peer-remote" if remote.is_none() => remote = Some(value),
            "--peer-remote-ca" if ca.is_none() => ca = Some(PathBuf::from(value)),
            "--since-ms" if since_ms.is_none() => {
                since_ms = Some(parse_cutoff(&value).ok_or_else(usage)?)
            }
            "--lese-check" if rule.is_none() => rule = Some(value),
            "--lese-harness" if harness.is_none() => {
                harness = Some(Card::parse(&value).ok_or_else(usage)?);
            }
            _ => return Err(usage()),
        }
    }
    let peer = match (socket, remote, ca) {
        (None, None, None) => None,
        (Some(socket), None, None) => Some(Peer::Socket(socket)),
        (None, Some(endpoint), Some(path)) => Some(Peer::Remote(RemoteOptions {
            endpoint,
            trust: RemoteTrust::CaFile(path),
        })),
        _ => return Err(usage()),
    };
    Ok(LiveOptions {
        left,
        right,
        peer,
        since_ms,
        rule,
        harness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_selection_cannot_mix_bindings_credentials_or_transports() {
        let read = |s: &str| parse(s.split_whitespace().map(str::to_string));
        let options = read("compare-live alpha@7 beta --since-ms 42 --peer-socket other").unwrap();
        assert_eq!(options.left.revision, Some(Revision(7)));
        assert_eq!(options.right.revision, None);
        assert_eq!(options.since_ms, Some(42));
        assert_eq!(options.peer, Some(Peer::Socket("other".into())));
        assert_eq!(options.harness, None);
        assert_eq!(
            read("compare-live a b --lese-harness timeline")
                .unwrap()
                .harness,
            Some(Card::Timeline)
        );
        for input in [
            "compare-live a b --lese-harness refresh",
            "compare-live a b --lese-harness timeline --lese-harness timeline",
            "compare-live east/dns west/dns",
            "compare-live a@0 b",
            "compare-live a@07 b",
            "compare-live a@1@1 b",
            "compare-live a b --bindings one two",
            "compare-live a b --since-ms 1 --since-ms 2",
            "compare-live a b --since-ms 01",
            "compare-live a b --peer-remote https://example.test",
            "compare-live a b --peer-socket a --peer-remote https://example.test --peer-remote-ca ca",
            "compare-live a b --peer-token value",
            "compare-live a b --peer-socket a --peer-socket b",
        ] {
            assert!(read(input).is_err(), "{input}");
        }
    }
}

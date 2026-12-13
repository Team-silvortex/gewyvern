use super::{
    FactEnvelope, FactKind, PacketDir, PacketMetaFact, TcpMessageKind, payload_len, read_prefix,
};

pub(super) const MAX_PREFIX: usize = 24;

fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|&b| b == b' ')?;
    let tag = &bytes[..end];
    if !(1..=16).contains(&end)
        || !tag
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
    {
        return None;
    }
    Some((tag, &bytes[end + 1..]))
}

// Only the command/status word and its delimiter are evidence. Do not
// decode arguments or server text; even a long tag fits in the prefix.
fn word(bytes: &[u8], keyword: &[u8]) -> bool {
    bytes.get(keyword.len()) == Some(&b' ') && bytes[..keyword.len()].eq_ignore_ascii_case(keyword)
}

fn command(bytes: &[u8], len: usize, select: bool) -> Option<&[u8]> {
    let (tag, rest) = split(bytes)?;
    let (name, min_args) = if select {
        (b"SELECT".as_slice(), 1)
    } else {
        (b"LOGIN".as_slice(), 3)
    };
    (word(rest, name) && len >= tag.len() + name.len() + min_args + 4).then_some(tag)
}

pub(super) fn matches<'a>(
    kind: TcpMessageKind,
    fact: &FactEnvelope,
    p: &PacketMetaFact,
    len: usize,
    facts: impl DoubleEndedIterator<Item = &'a FactEnvelope>,
) -> bool {
    use TcpMessageKind::*;
    let mut buf = [0; MAX_PREFIX];
    let bytes = read_prefix(p, &mut buf[..len.min(MAX_PREFIX)]);
    match kind {
        ImapBanner => return len >= 8 && bytes.strip_prefix(b"* ").is_some_and(|v| word(v, b"OK")),
        ImapLogin | ImapSelect => return command(bytes, len, kind == ImapSelect).is_some(),
        _ => {}
    }
    let Some((tag, rest)) = split(bytes) else {
        return false;
    };
    let status = if kind == ImapLoginNo { b"NO" } else { b"OK" };
    if !word(rest, status) || len < tag.len() + 7 || matches!(p.sk_cookie, None | Some(0)) {
        return false;
    }
    // A tagged OK alone cannot distinguish LOGIN from SELECT. A prior
    // completion or another command with this tag supersedes the old one.
    for earlier in facts.rev().filter(|f| f.id < fact.id).take(64) {
        let FactKind::PacketMeta(q) = &earlier.kind else {
            continue;
        };
        if earlier.session != fact.session
            || earlier.ts > fact.ts
            || q.netns != p.netns
            || q.sk_cookie != p.sk_cookie
            || q.l3_proto != p.l3_proto
            || q.local_port != p.local_port
            || q.remote_port != p.remote_port
        {
            continue;
        }
        let Some(size) = payload_len(q) else { continue };
        let mut prior = [0; MAX_PREFIX];
        let candidate = read_prefix(q, &mut prior[..size.min(MAX_PREFIX)]);
        let Some((prev, _)) = split(candidate) else {
            continue;
        };
        if prev == tag {
            return q.dir == PacketDir::Egress
                && command(candidate, size, kind == ImapSelectOk).is_some();
        }
    }
    false
}

//! Packet-local HTTP/1 request candidates, not stream reassembly or URL normalization.
use super::FlowPredicate;
use std::collections::BTreeMap;

pub(super) const MAX_LINE_BYTES: u16 = 128;

impl FlowPredicate {
    pub(crate) const HTTP_METHODS: &'static [&'static str] =
        &["GET", "POST", "PUT", "HEAD", "PATCH", "DELETE", "OPTIONS"];

    pub(crate) fn http_request_observed(
        remote_port: u16,
        method: &str,
        path: &str,
    ) -> Option<Self> {
        if remote_port == 0
            || !Self::HTTP_METHODS.contains(&method)
            || method.len() + path.len() + "  HTTP/1.1\r\n".len() > usize::from(MAX_LINE_BYTES)
        {
            return None;
        }
        let mut segments = path.strip_prefix('/')?.split('/').peekable();
        while let Some(segment) = segments.next() {
            match segment {
                "*" => (),
                "**" if segments.peek().is_none() => (),
                _ if literal(segment) => (),
                _ => return None,
            }
        }
        Some(Self::HttpRequestObserved {
            remote_port,
            method: method.into(),
            path: path.into(),
        })
    }
}

fn literal(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

pub(super) fn matches(payload: &BTreeMap<u16, u8>, method: &str, path: &str) -> bool {
    let mut line = [0u8; MAX_LINE_BYTES as usize];
    for (i, (&offset, &byte)) in payload.iter().take(line.len()).enumerate() {
        if usize::from(offset) != i {
            return false;
        }
        if byte == b'\n' {
            return std::str::from_utf8(&line[..i])
                .is_ok_and(|line| matched_target(line, method, path).is_some());
        }
        line[i] = byte;
    }
    false
}

pub(super) fn matched_target<'a>(line: &'a str, method: &str, path: &str) -> Option<&'a str> {
    if line.len() >= usize::from(MAX_LINE_BYTES) {
        return None;
    }
    let mut words = line.split(' ');
    let (Some(verb), Some(target), Some("HTTP/1.0\r" | "HTTP/1.1\r"), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return None;
    };
    if verb != method
        || !target
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'#' | b'\\'))
    {
        return None;
    }
    let resource = target
        .split_once('?')
        .map_or(target, |(resource, _)| resource);
    matches_path(resource.strip_prefix('/')?, path).then_some(target)
}

fn matches_path(resource: &str, path: &str) -> bool {
    let mut actual = resource.split('/');
    for expected in path.split('/').skip(1) {
        let Some(segment) = actual.next() else {
            return false;
        };
        match expected {
            "**" => return literal(segment) && actual.all(literal),
            "*" if literal(segment) => (),
            _ if expected == segment && literal(segment) => (),
            _ => return false,
        }
    }
    actual.next().is_none()
}

/// A complete, unencoded JSON entity with unambiguous HTTP/1 framing.
pub(super) fn json_body(rest: &[u8]) -> Option<&[u8]> {
    let split = rest.windows(4).position(|w| w == b"\r\n\r\n")?;
    let headers = std::str::from_utf8(&rest[..split]).ok()?;
    let mut length = None;
    let mut json = false;
    for header in headers.split("\r\n") {
        let (name, value) = header.split_once(':')?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !value.bytes().all(|b| b == b'\t' || (32..=126).contains(&b))
        {
            return None;
        }
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            length = Some(value.parse::<usize>().ok()?);
        } else if name.eq_ignore_ascii_case("content-type") {
            if json
                || !value
                    .split(';')
                    .next()?
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            {
                return None;
            }
            json = true;
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-encoding")
        {
            return None;
        }
    }
    if !json {
        return None;
    }
    let body = rest[split + 4..].get(..length?)?;
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_offsets_are_not_compacted_into_a_request() {
        let line = b"GET /books/_search HTTP/1.1\r\n";
        let mut sample: BTreeMap<_, _> = (0u16..).zip(line.iter().copied()).collect();
        sample.insert(80, b'x');
        assert!(matches(&sample, "GET", "/*/_search"));
        // Removing the 'o' would still leave a valid wildcard if offsets were ignored.
        sample.remove(&6);
        assert!(!matches(&sample, "GET", "/*/_search"));
    }

    #[test]
    fn patterns_require_literal_segments_or_whole_wildcards() {
        for pattern in [
            "", "kv", "/a//b", "/a/*b", "/a/**/b", "/a/..", "/a?key=1", "/a#b",
        ] {
            assert!(FlowPredicate::http_request_observed(8500, "GET", pattern).is_none());
        }
        assert!(FlowPredicate::http_request_observed(0, "GET", "/a").is_none());
        assert!(FlowPredicate::http_request_observed(80, "get", "/a").is_none());
        assert!(
            FlowPredicate::http_request_observed(80, "GET", &format!("/{}", "x".repeat(128)))
                .is_none()
        );
    }
}

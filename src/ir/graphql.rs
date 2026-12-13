//! Aligned GraphQL HTTP request candidates. Never search arbitrary body or frame bytes.
use super::{FlowPredicate, http_request};
use std::collections::BTreeMap;

pub(super) const MAX_BYTES: u16 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphqlRequestKind {
    QueryGet,
    QueryPost,
    MutationPost,
    SubscriptionPost,
}

impl GraphqlRequestKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::QueryGet => "query_get",
            Self::QueryPost => "query_post",
            Self::MutationPost => "mutation_post",
            Self::SubscriptionPost => "subscription_post",
        }
    }

    fn method(self) -> &'static str {
        if self == Self::QueryGet {
            "GET"
        } else {
            "POST"
        }
    }
}

impl FlowPredicate {
    pub(crate) fn graphql_request_observed(
        remote_port: u16,
        label: &str,
        path: &str,
    ) -> Option<Self> {
        let kind = match label {
            "query_get" => GraphqlRequestKind::QueryGet,
            "query_post" => GraphqlRequestKind::QueryPost,
            "mutation_post" => GraphqlRequestKind::MutationPost,
            "subscription_post" => GraphqlRequestKind::SubscriptionPost,
            _ => return None,
        };
        let Self::HttpRequestObserved { path, .. } =
            Self::http_request_observed(remote_port, kind.method(), path)?
        else {
            return None;
        };
        Some(Self::GraphqlRequestObserved {
            remote_port,
            kind,
            path,
        })
    }
}

pub(super) fn matches(payload: &BTreeMap<u16, u8>, kind: GraphqlRequestKind, path: &str) -> bool {
    let mut buf = [0; MAX_BYTES as usize];
    let mut len = 0;
    for (&offset, &byte) in payload.iter().take(buf.len()) {
        if usize::from(offset) != len {
            break;
        }
        buf[len] = byte;
        len += 1;
        if kind == GraphqlRequestKind::QueryGet && byte == b'\n' {
            break;
        }
    }
    parse(&buf[..len], kind.method(), path)
        .is_some_and(|request| request.kind(kind.method()) == Some(kind))
}

#[derive(serde::Deserialize)]
struct Request {
    query: String,
    #[serde(rename = "operationName")]
    operation_name: Option<String>,
}

fn parse(bytes: &[u8], method: &str, path: &str) -> Option<Request> {
    let end = bytes.iter().position(|byte| *byte == b'\n')?;
    let line = std::str::from_utf8(&bytes[..end]).ok()?;
    let target = http_request::matched_target(line, method, path)?;
    if method == "GET" {
        return parse_query(target.split_once('?')?.1);
    }
    if target.contains('?') {
        return None;
    }
    let body = http_request::json_body(&bytes[end + 1..])?;
    // Serde also accepts positional arrays for structs, not a GraphQL envelope.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn parse_query(parameters: &str) -> Option<Request> {
    let mut query = None;
    let mut operation_name = None;
    for pair in parameters.split('&') {
        let (key, value) = pair.split_once('=')?;
        let field = match decode(key)?.as_str() {
            "query" => &mut query,
            "operationName" => &mut operation_name,
            _ => continue,
        };
        if field.is_some() {
            return None;
        }
        *field = Some(decode(value)?);
    }
    Some(Request {
        query: query?,
        operation_name,
    })
}

fn decode(value: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(b) = bytes.next() {
        decoded.push(match b {
            b'+' => b' ',
            b'%' => {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                (high * 16 + low) as u8
            }
            _ => b,
        });
    }
    String::from_utf8(decoded).ok()
}

impl Request {
    // Only a single simple operation. Avoid guessing across comments, quoted braces,
    // fragments, variable definitions or a second top-level selection.
    fn kind(&self, method: &str) -> Option<GraphqlRequestKind> {
        use GraphqlRequestKind::*;
        let (head, selection) = self.query.trim().strip_suffix('}')?.split_once('{')?;
        let mut words = head.split_ascii_whitespace();
        let kind = match (method, words.next()) {
            ("GET", None | Some("query")) => QueryGet,
            ("POST", None | Some("query")) => QueryPost,
            ("POST", Some("mutation")) => MutationPost,
            ("POST", Some("subscription")) => SubscriptionPost,
            _ => return None,
        };
        let name = words.next();
        if words.next().is_some()
            || name.is_some_and(|n| !is_name(n))
            || self
                .operation_name
                .as_deref()
                .is_some_and(|n| !n.is_empty() && Some(n) != name)
        {
            return None;
        }
        let first = selection.trim_start().bytes().next()?;
        if !first.is_ascii_alphabetic() && first != b'_' {
            return None;
        }
        let mut depth = 0usize;
        for byte in selection.bytes() {
            match byte {
                b'{' => depth += 1,
                b'}' => depth = depth.checked_sub(1)?,
                b'"' | b'#' | b'\\' => return None,
                _ => (),
            }
        }
        (depth == 0).then_some(kind)
    }
}

fn is_name(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_needs_the_complete_declared_body_within_the_sample() {
        let kind = GraphqlRequestKind::QueryPost;
        let header = "POST /graphql HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: ";
        let body = r#"  {"query":"query { a }"}"#;
        for size in [256, 257] {
            let length = size - header.len() - "000\r\n\r\n".len();
            let request = format!("{header}{length}\r\n\r\n{body:<length$}");
            assert_eq!(request.len(), size);
            let mut bytes: BTreeMap<_, _> = (0..).zip(request.bytes()).collect();
            assert_eq!(matches(&bytes, kind, "/graphql"), size == 256);
            bytes.remove(&100);
            assert!(!matches(&bytes, kind, "/graphql"));
        }
    }
}

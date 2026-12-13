//! A bounded HTTP shape, not proof of service identity or object access.
use super::{PacketDir, TcpMessageKind};

struct Headers<'a> {
    first: &'a str,
    host: Option<&'a str>,
    length: Option<usize>,
    end: usize,
}

fn headers(bytes: &[u8], dir: PacketDir) -> Option<Headers<'_>> {
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let mut lines = std::str::from_utf8(&bytes[..end]).ok()?.split("\r\n");
    let first = lines.next()?;
    if first.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    let mut host = None;
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
        {
            return None;
        }
        if dir == PacketDir::Ingress {
            continue;
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("host") {
            if host.replace(value).is_some() {
                return None;
            }
        } else if name.eq_ignore_ascii_case("content-length") {
            if !value.bytes().all(|b| b.is_ascii_digit())
                || length.replace(value.parse::<usize>().ok()?).is_some()
            {
                return None;
            }
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("x-amz-copy-source")
        {
            return None;
        }
    }
    Some(Headers {
        first,
        host,
        length,
        end,
    })
}

pub(super) fn classify(bytes: &[u8], len: usize, dir: PacketDir) -> Option<TcpMessageKind> {
    let Headers {
        first,
        host,
        length,
        end,
    } = headers(bytes, dir)?;
    if dir == PacketDir::Ingress {
        return (200..=599)
            .contains(&status(first)?)
            .then_some(TcpMessageKind::S3Response);
    }
    let (method, path) = first.strip_suffix(" HTTP/1.1")?.split_once(' ')?;
    let target = path.strip_prefix('/')?;
    // No subresources, presigned URLs, pipelined tail or split uploads.
    if target.contains(['?', '#'])
        || !target.bytes().all(|b| b.is_ascii_graphic())
        || len.checked_sub(end + 4)? != length.unwrap_or(0)
        || (method != "PUT" && length.unwrap_or(0) != 0)
    {
        return None;
    }
    if !virtual_host(host?)? {
        if target.is_empty() && method == "GET" {
            return Some(TcpMessageKind::S3ListBuckets);
        }
        let (bucket, key) = target.split_once('/')?;
        if !bucket_name(bucket) || key.is_empty() {
            return None;
        }
    } else if target.is_empty() {
        return None;
    }
    match method {
        "GET" => Some(TcpMessageKind::S3GetObject),
        "HEAD" => Some(TcpMessageKind::S3HeadObject),
        "PUT" => Some(TcpMessageKind::S3PutObject),
        "DELETE" => Some(TcpMessageKind::S3DeleteObject),
        _ => None,
    }
}

fn bucket_name(name: &str) -> bool {
    (3..=63).contains(&name.len())
        && name.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn virtual_host(host: &str) -> Option<bool> {
    let host = host
        .strip_suffix(":80")
        .unwrap_or(host)
        .to_ascii_lowercase();
    let endpoint = host.strip_suffix(".amazonaws.com")?;
    let service = if endpoint == "s3" || endpoint.ends_with(".s3") {
        endpoint
    } else {
        let (service, region) = endpoint.rsplit_once('.')?;
        let (area, number) = region.rsplit_once('-')?;
        if !area.contains('-')
            || !bucket_name(area)
            || number.is_empty()
            || !number.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        service
    };
    if service == "s3" {
        Some(false)
    } else {
        bucket_name(service.strip_suffix(".s3")?).then_some(true)
    }
}

fn status(first: &str) -> Option<u16> {
    let (code, _) = first.strip_prefix("HTTP/1.1 ")?.split_once(' ')?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    code.parse().ok()
}

impl TcpMessageKind {
    // Do not retire an outstanding request on an isolated informational
    // response. A protocol switch or any unparsed payload still breaks pairing.
    pub(crate) fn s3_interim(p: &super::PacketMetaFact) -> bool {
        let Some(len) = super::payload_len(p).filter(|&n| n <= 512) else {
            return false;
        };
        let mut buf = [0; 512];
        let bytes = super::read_prefix(p, &mut buf[..len]);
        if bytes.len() != len {
            return false;
        }
        let Some(Headers { first, end, .. }) = headers(bytes, PacketDir::Ingress) else {
            return false;
        };
        end + 4 == len && matches!(status(first), Some(100 | 102..=199))
    }
}

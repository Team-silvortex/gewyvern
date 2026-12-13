use super::{Frame, RpcFrameKind};

pub(super) fn parse(bytes: &[u8], kind: RpcFrameKind) -> Option<Frame> {
    let [a, b, c, ty, flags, s0, s1, s2, s3, rest @ ..] = bytes else {
        return None;
    };
    let len = u32::from_be_bytes([0, *a, *b, *c]) as usize;
    let stream = u32::from_be_bytes([*s0, *s1, *s2, *s3]);
    // Client-created HTTP/2 streams are odd. Only one aligned, complete frame.
    if stream & 0x8000_0001 != 1 || rest.len() != len {
        return None;
    }
    let payload = rest;
    let messages = match (kind, *ty, *flags) {
        (RpcFrameKind::GrpcRequest, 1, 4) if headers(payload, false).is_some() => 0,
        (RpcFrameKind::GrpcStatus, 1, 5) if headers(payload, true).is_some() => 0,
        (RpcFrameKind::GrpcSend | RpcFrameKind::GrpcReceive, 0, 0 | 1) => message_count(payload)?,
        _ => return None,
    };
    Some(Frame {
        stream: stream.into(),
        messages,
        ..Frame::default()
    })
}

fn message_count(mut bytes: &[u8]) -> Option<usize> {
    let mut count = 0;
    while !bytes.is_empty() {
        let [0 | 1, a, b, c, d, rest @ ..] = bytes else {
            return None;
        };
        bytes = rest.get(u32::from_be_bytes([*a, *b, *c, *d]) as usize..)?;
        count += 1;
    }
    (count > 0).then_some(count)
}

// Static HPACK entries and short, non-Huffman literals only. Never search
// inside a header value for a field name or infer missing dynamic-table state.
fn headers(mut block: &[u8], trailer: bool) -> Option<()> {
    let (mut post, mut scheme, mut path, mut content, mut te, mut status, mut authority) =
        (false, false, false, false, false, false, false);
    let mut regular = false;
    while let Some((&tag, rest)) = block.split_first() {
        block = rest;
        match tag {
            0x83 if !trailer && !post && !regular => post = true,
            0x86 | 0x87 if !trailer && !scheme && !regular => scheme = true,
            0x04 | 0x44 if !trailer && !path && !regular => {
                let value = literal(&mut block)?;
                let (service, method) = value.strip_prefix('/')?.split_once('/')?;
                if service.is_empty()
                    || method.is_empty()
                    || method.contains('/')
                    || value.contains(' ')
                {
                    return None;
                }
                path = true;
            }
            0x01 | 0x41 if !trailer && !regular && !authority => {
                if literal(&mut block)?.is_empty() {
                    return None;
                }
                authority = true;
            }
            0x0f | 0x5f if !trailer && !content => {
                if tag == 0x0f {
                    block = block.strip_prefix(&[16])?;
                }
                if !grpc_content_type(literal(&mut block)?) {
                    return None;
                }
                regular = true;
                content = true;
            }
            0x00 | 0x10 | 0x40 => {
                let name = literal(&mut block)?;
                let value = literal(&mut block)?;
                if name.is_empty()
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                {
                    return None;
                }
                regular = true;
                match name {
                    "grpc-status"
                        if trailer
                            && !status
                            && matches!(value.as_bytes(), [b'0'..=b'9'] | [b'1', b'0'..=b'6']) =>
                    {
                        status = true
                    }
                    "content-type" if !trailer && !content && grpc_content_type(value) => {
                        content = true
                    }
                    "te" if !trailer && !te && value == "trailers" => te = true,
                    "grpc-status" | "content-type" | "te" => return None,
                    _ => (),
                }
            }
            _ => return None,
        }
    }
    (if trailer {
        status
    } else {
        post && scheme && path && content && te
    })
    .then_some(())
}

fn grpc_content_type(value: &str) -> bool {
    matches!(
        value,
        "application/grpc" | "application/grpc+proto" | "application/grpc+json"
    )
}

fn literal<'a>(block: &mut &'a [u8]) -> Option<&'a str> {
    let (&n, rest) = block.split_first()?;
    if n >= 127 {
        return None;
    }
    let (value, tail) = rest.split_at_checked(usize::from(n))?;
    *block = tail;
    value.iter().all(|b| (32..=126).contains(b)).then_some(())?;
    std::str::from_utf8(value).ok()
}

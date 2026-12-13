//! Decoded, redacted application evidence only. Never interpret raw UDP as
//! an authenticated exchange or inspect credentials, padding or relay data.
use super::{
    Frame, RpcFrameKind,
    http3::{sized, stream_data, varint},
};

fn headers(mut data: &[u8], request: bool) -> Option<bool> {
    if varint(&mut data)? != 1 {
        return None;
    }
    let fields = sized(&mut data)?.strip_prefix(&[0, 0])?;
    if !data.is_empty() {
        return None;
    }
    // A deliberately narrow static QPACK projection. The request keeps only
    // POST, https, :authority and :path. No private HTTP fields are needed.
    if request {
        let request = super::http3::request_fields(fields)?;
        return (request.method == 0xd4
            && request.scheme == 0xd7
            && request.authority == b"hysteria"
            && request.path == b"/auth")
            .then_some(false);
    }
    // Static name reference 24 (:status) and a literal hysteria-udp field.
    match fields.strip_prefix(b"\x5f\x09\x03233\x27\x05hysteria-udp")? {
        b"\x04true" => Some(true),
        b"\x05false" => Some(false),
        _ => None,
    }
}

fn address(data: &mut &[u8]) -> Option<()> {
    let addr = sized(data)?;
    let i = addr.iter().rposition(|&b| b == b':')?;
    let port = std::str::from_utf8(&addr[i + 1..]).ok()?;
    (i > 0
        && addr[..i].iter().all(u8::is_ascii_graphic)
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().ok()? != 0)
        .then_some(())
}

pub(super) fn parse(bytes: &[u8], kind: RpcFrameKind) -> Option<Frame> {
    use RpcFrameKind::*;
    if matches!(kind, Hy2UdpSend | Hy2UdpReceive) {
        let mut remaining = bytes.strip_prefix(&[0x31])?;
        let mut msg = sized(&mut remaining)?;
        let session = u32::from_be_bytes(msg.get(..4)?.try_into().ok()?);
        // Only one unfragmented message. Packet ID is not a response key.
        if msg.get(7) != Some(&1) {
            return None;
        }
        msg = &msg[8..];
        address(&mut msg)?;
        return Some(Frame {
            datagram_session: Some(session),
            ..Frame::default()
        });
    }
    let (stream, mut data) = stream_data(bytes)?;
    let mut frame = Frame {
        stream,
        ..Frame::default()
    };
    match kind {
        Hy2AuthRequest | Hy2AuthResponse => {
            frame.udp_enabled = headers(data, kind == Hy2AuthRequest)?
        }
        Hy2TcpRequest => {
            if varint(&mut data)? != 0x401 {
                return None;
            }
            address(&mut data)?;
            sized(&mut data)?;
        }
        Hy2TcpResponse => {
            data = data.strip_prefix(&[0])?;
            sized(&mut data)?;
            sized(&mut data)?;
        }
        _ => return None,
    }
    Some(frame)
}

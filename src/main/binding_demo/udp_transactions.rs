//! Inert, in-memory observations. Matching is left to the selected program.
use super::{
    Duration, ErrorCategory, FactEnvelope, FactId, MachineError, PacketDir, SessionId, SystemTime,
};
use PacketDir::{Egress, Ingress};
use gewyvern::packet_capture::{CapturedUdpDatagram, PacketObservation};
use std::net::SocketAddr;

type Sample = (PacketDir, u16, Vec<u8>);

pub(super) fn samples(operation: &str) -> Option<Vec<Sample>> {
    use gewyvern::ir::UdpMessageKind::*;
    Some(match gewyvern::ir::UdpMessageKind::from_label(operation)? {
        CoapGet => coap(1, 0x45),
        CoapPost => coap(2, 0x41),
        CoapPut => coap(3, 0x44),
        CoapDelete => coap(4, 0x42),
        SipRegister => sip("REGISTER"),
        SipInvite => sip("INVITE"),
        SipBye => sip("BYE"),
        SsdpDiscovery => vec![
            (Egress, 1900, b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: upnp:rootdevice\r\n\r\n".to_vec()),
            (Ingress, 1900, b"HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\nUSN: uuid:fixture::upnp:rootdevice\r\n\r\n".to_vec()),
        ],
        TftpRead => tftp(1, &[0, 3, 0, 1, 42]),
        TftpWrite => tftp(2, &[0, 4, 0, 0]),
        TftpError => tftp(1, b"\0\x05\0\x01missing\0"),
        RadiusAccess | RadiusDenied | RadiusChallenge => radius(),
        KerberosAs | KerberosTgs | KerberosAsError => kerberos(),
        _ => return None,
    })
}

fn coap(method: u8, response: u8) -> Vec<Sample> {
    // Two outstanding requests on the same socket, answered in reverse order.
    vec![
        (Egress, 5683, vec![0x41, method, 0, 1, 1]),
        (Egress, 5683, vec![0x41, method, 0, 2, 2]),
        (Ingress, 5683, vec![0x61, response, 0, 2, 2]),
        (Ingress, 5683, vec![0x61, response, 0, 1, 1]),
    ]
}

fn tftp(opcode: u8, response: &[u8]) -> Vec<Sample> {
    let mut request = vec![0, opcode];
    request.extend(b"fixture\0octet\0");
    vec![(Egress, 69, request), (Ingress, 31001, response.to_vec())]
}

fn sip(method: &str) -> Vec<Sample> {
    let headers = format!(
        "v:SIP/2.0/UDP x;branch=z9hG4bK-a\r\nf:a\r\nt:b\r\ni:demo\r\nCSeq:42 {method}\r\nl:0\r\n\r\n"
    );
    vec![
        (
            Egress,
            5060,
            format!("{method} sip:example.test SIP/2.0\r\n{headers}").into_bytes(),
        ),
        (
            Ingress,
            5060,
            format!("SIP/2.0 200 OK\r\n{headers}").into_bytes(),
        ),
    ]
}

// Only synthetic outer envelopes. No valid authenticators, identities or tickets.
fn radius() -> Vec<Sample> {
    let header = |code, id| {
        let mut bytes = vec![0; 20];
        bytes[..4].copy_from_slice(&[code, id, 0, 20]);
        bytes
    };
    let marked = |code, id, tag| {
        let mut bytes = header(code, id);
        bytes[3] = 23;
        bytes.extend([24, 3, tag]);
        bytes
    };
    // Three requests answered in reverse order, then two linked rounds.
    vec![
        (Egress, 1812, header(1, 40)),
        (Egress, 1812, header(1, 41)),
        (Egress, 1812, header(1, 42)),
        (Ingress, 1812, header(2, 42)),
        (Ingress, 1812, header(3, 41)),
        (Ingress, 1812, marked(11, 40, 1)),
        (Egress, 1812, marked(1, 43, 1)),
        (Ingress, 1812, marked(11, 43, 2)),
        (Egress, 1812, marked(1, 44, 2)),
        (Ingress, 1812, header(2, 44)),
    ]
}

fn kerberos() -> Vec<Sample> {
    fn envelope(code: u8) -> Vec<u8> {
        let (first, rest): (u8, &[u8]) = match code {
            10 | 12 => (0xa1, b"\xa4\x04\x30\x02\x05\0"),
            30 => (0xa0, b"\xa4\x11\x18\x0f20000101000000Z\xa5\x03\x02\x01\0\xa6\x03\x02\x01\x19\xa9\x03\x1b\x01-\xaa\x04\x30\x02\x05\0"),
            _ => (0xa0, b"\xa3\x03\x1b\x01-\xa4\x04\x30\x02\x05\0\xa5\x04\x61\x02\x30\0\xa6\x04\x30\x02\x05\0"),
        };
        let n = 10 + rest.len() as u8;
        let mut bytes = vec![
            0x60 | code,
            n + 2,
            0x30,
            n,
            first,
            3,
            2,
            1,
            5,
            first + 1,
            3,
            2,
            1,
            code,
        ];
        bytes.extend(rest);
        bytes
    }
    // No echoed ID: keep these sequential, including both kinds of error.
    [(10, 11), (12, 13), (10, 30), (12, 30)]
        .into_iter()
        .flat_map(|(request, reply)| {
            [
                (Egress, 88, envelope(request)),
                (Ingress, 88, envelope(reply)),
            ]
        })
        .collect()
}

pub(super) fn facts(
    base: SystemTime,
    samples: Vec<Sample>,
) -> Result<Vec<FactEnvelope>, MachineError> {
    let local = SocketAddr::from(([127, 0, 0, 1], 49000));
    samples
        .into_iter()
        .enumerate()
        .map(|(index, (direction, port, bytes))| {
            let peer = SocketAddr::from(([127, 0, 0, 2], port));
            let (source, destination) = if direction == Egress {
                (local, peer)
            } else {
                (peer, local)
            };
            CapturedUdpDatagram {
                source,
                destination,
                ip_header_len: 20,
                total_len: 28 + bytes.len() as u32,
                payload_len: bytes.len() as u16,
                payload_prefix: &bytes,
            }
            .into_fact(PacketObservation {
                id: FactId(index as u64 + 1),
                session: SessionId(2),
                ts: base + Duration::from_millis(index as u64 * 10),
                cpu: 0,
                ifindex: 1,
                netns: 1,
                socket_cookie: 42,
                direction,
            })
            .map_err(|e| {
                MachineError::new(e.code(), ErrorCategory::Internal, e.to_string(), false, 1)
            })
        })
        .collect()
}

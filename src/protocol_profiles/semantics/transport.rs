use super::common::{failure, summary};
use crate::protocol_profiles::ProtocolEntrySemanticsSummary;

pub(super) fn http_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "connect" => summary(
            "http-connect-tunnel-path",
            "HTTP CONNECT tunnel establishment through an explicit proxy",
            Some("CONNECT request + 200 tunnel response"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "authenticated-tunnel" => summary(
            "http-connect-authenticated-tunnel-path",
            "HTTP CONNECT tunnel established after proxy authentication",
            Some("Proxy-Authorization + 200 tunnel response"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "auth-required" => summary(
            "http-connect-auth-required-path",
            "HTTP proxy demands credentials before opening a CONNECT tunnel",
            Some("407 Proxy Authentication Required"),
            Some("server_denied"),
            Some("auth_required"),
            Some("direct_protocol_signal"),
        ),
        "denied" => failure(
            "proxy tunnel refusal after CONNECT policy evaluation",
            Some("403"),
            Some("server_denied"),
            Some("access_denied"),
        ),
        _ => None,
    }
}

pub(super) fn https_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "connect" => summary(
            "https-connect-path",
            "Client proposes HTTP over TLS on TCP/443; negotiation and request outcome unknown",
            Some("ClientHello ALPN offers h2 or http/1.1"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        _ => None,
    }
}

pub(super) fn http3_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "close" => failure(
            "HTTP/3 request headers followed by a peer connection close; response completion is unknown",
            Some("CONNECTION_CLOSE"),
            Some("peer_closed"),
            Some("transport_terminated"),
        ),
        "server-close" => failure(
            "HTTP/3 request and response headers on one stream followed by a local connection close",
            Some("CONNECTION_CLOSE"),
            Some("local_closed"),
            Some("server_terminated_session"),
        ),
        _ => None,
    }
}

pub(super) fn grpc_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "call" => summary(
            "rpc-call-path",
            "gRPC request headers and one complete message per direction on the same observed HTTP/2 stream",
            Some("content-type: application/grpc"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "status" => summary(
            "rpc-status-path",
            "gRPC request followed by a matching terminal grpc-status trailer, including status zero",
            Some("grpc-status trailer"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "stream" => summary(
            "rpc-stream-path",
            "Multiple framed messages in one direction and a message in the other on one gRPC stream",
            Some("repeated gRPC message envelopes"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        _ => None,
    }
}

pub(super) fn websocket_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "upgrade" => summary(
            "websocket-upgrade-path",
            "HTTP/1.1 WebSocket upgrade request and matching 101 response",
            Some("Version 13 GET + matching Sec-WebSocket-Accept"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "frame" => summary(
            "websocket-frame-path",
            "Single WebSocket data frame candidate; upgrade not established by this entry",
            Some("Directional mask and length of a final text or binary frame"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "close" => failure(
            "WebSocket close frame candidate, not confirmation of shutdown",
            Some("Final close control frame with directional mask and bounded length"),
            Some("peer_or_local_close_observed"),
            Some("close_frame_observed"),
        ),
        _ => None,
    }
}

pub(super) fn tls_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "client" => summary(
            "tls-client-path",
            "client-side TLS handshake posture and outbound secure transport setup",
            Some("ClientHello-oriented TCP stream"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "server" => summary(
            "tls-server-path",
            "server-side TLS accept path and inbound secure transport setup",
            Some("ServerHello-oriented TCP stream"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "alert" => failure(
            "TLS alert record observed during secure transport negotiation or shutdown",
            Some("TLS record content type 0x15"),
            Some("peer_or_local_alert"),
            Some("tls_alert"),
        ),
        "certificate" => summary(
            "tls-certificate-path",
            "plaintext TLS certificate handshake message carrying peer identity material",
            Some("TLS handshake message type 0x0b"),
            Some("certificate_not_visible"),
            Some("encrypted_tls13_or_fragmented_record"),
            Some("protocol_entry_signal"),
        ),
        _ => None,
    }
}

pub(super) fn graphql_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "query" => summary(
            "graphql-query-path",
            "GraphQL read-style operation transported over HTTP GET or POST",
            Some("GET /graphql with query parameter or POST /graphql with a JSON query document"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "mutation" => summary(
            "graphql-mutation-path",
            "GraphQL write-style operation transported over HTTP POST",
            Some("POST /graphql with a JSON mutation document"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "subscription" => summary(
            "graphql-subscription-path",
            "GraphQL subscription declaration, not stream setup or delivery",
            Some("POST /graphql with a JSON subscription document"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        _ => None,
    }
}

pub(super) fn socks5_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "session" => summary(
            "socks5-connect-path",
            "SOCKS5 no-auth negotiation and a successful CONNECT reply on one socket",
            Some("method 0x00 + reply 0x00"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "auth" => summary(
            "socks5-auth-connect-path",
            "SOCKS5 password-method negotiation, status and successful CONNECT reply",
            Some("auth status 0x00 + reply 0x00"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "denied" => failure(
            "upstream connect refusal after no-auth method selection",
            None,
            Some("server_denied"),
            Some("access_denied"),
        ),
        "auth-denied" => failure(
            "username/password rejection during proxy auth exchange",
            None,
            Some("server_denied"),
            Some("access_denied"),
        ),
        "auth-connect-denied" => failure(
            "upstream connect refusal after authenticated proxy setup",
            None,
            Some("server_denied"),
            Some("access_denied"),
        ),
        _ => None,
    }
}

pub(super) fn rdp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "connect" => (
            "remote-desktop-connect-path",
            "RDP TPKT/X.224 request and matching confirmation, not proof of login",
            Some("X.224 connection request"),
        ),
        "channel" => (
            "remote-desktop-channel-path",
            "RDP MCS data in both directions on one channel, not proof of desktop activity",
            Some("X.224 data TPDU"),
        ),
        "denied" => (
            "remote-desktop-denied-path",
            "RDP setup answered by X.224 disconnect or negotiation failure, not a user access decision",
            Some("X.224 disconnect or negotiation failure"),
        ),
        _ => return None,
    };
    if entry == "denied" {
        return summary(
            category,
            operator_focus,
            typical_signal,
            Some("server_denied"),
            Some("rdp_negotiation_failed"),
            Some("direct_protocol_signal"),
        );
    }
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn stun_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "binding" => summary(
            "nat-binding-path",
            "bounded modern STUN Binding request and success candidates; no public NAT, ICE, integrity or transaction-correlation proof",
            Some("Binding Request + Binding Success Response"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "binding-error" => failure(
            "bounded Binding error candidate with an ERROR-CODE field; not necessarily authentication or access denial",
            None,
            Some("semantic_error"),
            Some("protocol_error"),
        ),
        "allocate" => summary(
            "relay-allocation-path",
            "TURN allocate request and success response for relay candidate setup",
            Some("Allocate Request + Success Response"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "refresh" => summary(
            "relay-refresh-path",
            "TURN refresh request and success response for relay lifetime maintenance",
            Some("Refresh Request + Success Response"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        _ => None,
    }
}

pub(super) fn tftp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "read" => summary(
            "tftp-read-path",
            "TFTP read request and DATA block 1 on one client socket",
            Some("RRQ + DATA"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "write" => summary(
            "tftp-write-path",
            "TFTP write request and ACK block 0 on one client socket",
            Some("WRQ + ACK"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "error" => failure(
            "TFTP read request followed by an explicit ERROR on the client socket",
            Some("ERROR opcode 5"),
            Some("server_denied"),
            Some("transfer_failed"),
        ),
        _ => None,
    }
}

pub(super) fn icmp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "echo" => summary(
            "reachability-path",
            "ICMP echo request and reply with matching socket, identifier and sequence",
            Some("type 8 request / type 0 reply"),
            None,
            None,
            None,
        ),
        "unreachable" => failure(
            "inbound ICMP unreachable signal quoting IPv4, not attributed to an application",
            Some("type 3 unreachable"),
            Some("network_unreachable"),
            Some("remote_or_path_rejected"),
        ),
        _ => None,
    }
}

pub(super) fn icmpv6_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "echo" => summary(
            "reachability-path",
            "ICMPv6 echo request and reply with matching socket, identifier and sequence",
            Some("type 128 request / type 129 reply"),
            None,
            None,
            None,
        ),
        "unreachable" => failure(
            "inbound ICMPv6 unreachable signal quoting IPv6, not attributed to an application",
            Some("type 1 destination unreachable"),
            Some("network_unreachable"),
            Some("remote_or_path_rejected"),
        ),
        _ => None,
    }
}

pub(super) fn quic_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "retry" => summary(
            "continuation-path",
            "peer address-validation continuation during QUIC Retry evaluation",
            Some("Retry"),
            None,
            None,
            None,
        ),
        "close" => failure(
            "peer transport termination during QUIC connection close evaluation",
            Some("CONNECTION_CLOSE"),
            Some("peer_closed"),
            Some("transport_terminated"),
        ),
        "local-close" => failure(
            "local transport termination during QUIC connection close evaluation",
            Some("CONNECTION_CLOSE"),
            Some("local_closed"),
            Some("transport_terminated"),
        ),
        _ => None,
    }
}

pub(super) fn wireguard_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "handshake" => summary(
            "handshake-path",
            "WireGuard initiation and response candidates on one socket",
            Some("Matching initiation sender and response receiver indices"),
            None,
            None,
            None,
        ),
        "transport" => summary(
            "transport-path",
            "WireGuard transport header, including an empty keepalive candidate",
            Some("Type 4 with receiver index, counter and room for a tag"),
            None,
            None,
            None,
        ),
        "cookie" => summary(
            "continuation-path",
            "peer anti-abuse continuation during WireGuard cookie reply evaluation",
            Some("Cookie Reply"),
            None,
            None,
            None,
        ),
        _ => None,
    }
}

pub(super) fn ipsec_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "esp" => (
            "secure-encapsulation-path",
            "Native ESP fixed header and trailer space, not proof of protection",
            Some("IP protocol 50 ESP packet"),
        ),
        "ah" => (
            "secure-authentication-header-path",
            "Native AH fixed header and aligned declared length, not proof of authentication",
            Some("IP protocol 51 AH packet"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn vxlan_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "encap" => (
            "overlay-encapsulation-path",
            "VXLAN overlay traffic on UDP port 4789 carrying an inner Ethernet frame",
            Some("UDP destination 4789, VXLAN I flag and inner Ethernet header"),
        ),
        "vni" => (
            "overlay-tenant-path",
            "VXLAN VNI field present, not proof of tenant ownership",
            Some("VXLAN I flag, complete VNI and inner Ethernet header"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn geneve_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "encap" => (
            "overlay-encapsulation-path",
            "GENEVE overlay traffic on UDP port 6081 carrying a virtual network payload",
            Some("UDP destination 6081, Geneve v0 data and inner header"),
        ),
        "options" => (
            "overlay-option-path",
            "GENEVE packet carrying option metadata for extensible overlay debugging",
            Some("Geneve nonempty option list with consistent lengths and critical flag"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn l2tp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "control" => (
            "tunnel-control-path",
            "L2TPv2 control message framing, not tunnel establishment",
            Some("UDP/1701 control header and leading Message Type AVP"),
        ),
        "session" => (
            "tunnel-session-path",
            "L2TPv2 session header with a PPP protocol field",
            Some("UDP/1701 data header with tunnel and session IDs"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn pptp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "control" => (
            "tunnel-control-path",
            "Leading PPTP control header, not control-channel setup",
            Some("TCP/1723 type, length and PPTP magic cookie"),
        ),
        "data" => (
            "tunnel-data-path",
            "PPTP Enhanced GRE data header, independent of control traffic",
            Some("GREv1/0x880b with sequence, payload length and PPP protocol field"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn hy2_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "auth" => summary(
            "hy2-auth-path",
            "Redacted HTTP/3 request and matching HY2 status; identity not verified",
            Some("POST /auth + 233 on the same stream"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "tcp" => summary(
            "hy2-tcp-relay-path",
            "Paired TCP relay headers on a separate client stream after HY2 status 233",
            Some("TCP request + status zero"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "udp" => summary(
            "hy2-udp-relay-path",
            "Bidirectional HY2 datagram headers after UDP enablement; not a request-reply match",
            Some("Same datagram session ID"),
            None,
            None,
            Some("protocol_entry_signal"),
        ),
        "close" => failure(
            "peer QUIC close after a matching HY2 status 233, without evidence of delivery",
            Some("CONNECTION_CLOSE"),
            Some("peer_closed"),
            Some("secure_session_terminated"),
        ),
        "tcp-close" => failure(
            "peer QUIC close after a paired HY2 TCP relay header exchange",
            Some("CONNECTION_CLOSE"),
            Some("peer_closed"),
            Some("tcp_relay_terminated"),
        ),
        "udp-close" => failure(
            "peer QUIC close after HY2 datagrams with a shared session ID",
            Some("CONNECTION_CLOSE"),
            Some("peer_closed"),
            Some("udp_relay_terminated"),
        ),
        _ => None,
    }
}

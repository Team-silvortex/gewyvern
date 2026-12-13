use super::common::summary;
use crate::protocol_profiles::ProtocolEntrySemanticsSummary;

pub(super) fn arp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (operator_focus, typical_signal) = match entry {
        "request" => (
            "local-link address resolution request asking who owns an IPv4 address",
            Some("ARP opcode 1 who-has"),
        ),
        "reply" => (
            "inbound ARP reply advertising an IPv4 to MAC mapping, not proof of ownership",
            Some("ARP opcode 2 is-at"),
        ),
        _ => return None,
    };
    summary(
        "neighbor-resolution-path",
        operator_focus,
        typical_signal,
        None,
        None,
        None,
    )
}

pub(super) fn dns_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "udp" => summary(
            "name-resolution-path",
            "UDP DNS lookup request and response posture on the resolver path",
            Some("UDP DNS query and response"),
            None,
            None,
            None,
        ),
        "tcp" => summary(
            "name-resolution-path",
            "TCP-carried DNS query and response posture for stream-based resolver paths",
            Some("TCP DNS query with two-byte length prefix"),
            None,
            None,
            None,
        ),
        "error" => summary(
            "name-resolution-error",
            "UDP DNS resolver response carrying FORMERR, SERVFAIL, NXDOMAIN, or REFUSED",
            Some("DNS QR response with non-zero rcode"),
            Some("name_resolution_failed"),
            Some("dns_error_rcode"),
            Some("direct_protocol_signal"),
        ),
        "tcp-error" => summary(
            "name-resolution-error",
            "TCP-carried DNS resolver response carrying FORMERR, SERVFAIL, NXDOMAIN, or REFUSED",
            Some("TCP DNS QR response with non-zero rcode"),
            Some("name_resolution_failed"),
            Some("dns_tcp_error_rcode"),
            Some("direct_protocol_signal"),
        ),
        _ => None,
    }
}

pub(super) fn ndp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (operator_focus, typical_signal) = match entry {
        "solicit" => (
            "IPv6 neighbor solicitation asking who owns a target IPv6 address",
            Some("ICMPv6 type 135 neighbor solicitation"),
        ),
        "advertise" => (
            "inbound IPv6 neighbor advertisement, not proof of reachability or ownership",
            Some("ICMPv6 type 136 neighbor advertisement"),
        ),
        _ => return None,
    };
    summary(
        "neighbor-resolution-path",
        operator_focus,
        typical_signal,
        None,
        None,
        None,
    )
}

pub(super) fn bgp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (operator_focus, typical_signal) = match entry {
        "open" => (
            "BGP-4 OPEN message on TCP/179, not proof of session establishment",
            Some("BGP message type 1 OPEN"),
        ),
        "keepalive" => (
            "BGP KEEPALIVE message on TCP/179, not proof of peer health",
            Some("BGP message type 4 KEEPALIVE"),
        ),
        _ => return None,
    };
    summary(
        "routing-control-session",
        operator_focus,
        typical_signal,
        None,
        None,
        None,
    )
}

pub(super) fn ospf_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "hello" => (
            "link-state-neighbor-discovery",
            "OSPFv2 Hello on IP protocol 89, not proof of neighbor adjacency",
            Some("OSPF packet type 1 Hello"),
        ),
        "dbdesc" => (
            "link-state-database-sync",
            "OSPFv2 Database Description message, not proof of database synchronization",
            Some("OSPF packet type 2 Database Description"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn rip_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "request" => (
            "distance-vector-route-request",
            "RIP route table request asking a neighbor for distance-vector routes",
            Some("RIP command 1 on UDP/520"),
        ),
        "response" => (
            "distance-vector-route-update",
            "RIPv2 response carrying route metrics, not proof of route installation",
            Some("RIP command 2 on UDP/520"),
        ),
        "unreachable" => (
            "distance-vector-route-withdrawal",
            "RIP route update advertising an unreachable metric for one or more routes",
            Some("RIP command 2 with metric 16"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn gre_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "encap" => (
            "tunnel-encapsulation-path",
            "GREv0 encapsulation with a complete supported inner header",
            Some("IP protocol 47, GREv0 and inner IPv4, IPv6 or Ethernet header"),
        ),
        "keepalive" => (
            "tunnel-liveness-path",
            "GRE keepalive candidate, not confirmation of tunnel liveness",
            Some("empty GRE protocol type 0, bare or wrapped in GRE/IPv4"),
        ),
        _ => return None,
    };
    summary(category, operator_focus, typical_signal, None, None, None)
}

pub(super) fn mdns_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (operator_focus, typical_signal) = match entry {
        "query" => (
            "local-link multicast name lookup from a host toward nearby responders",
            Some("query flags 0x0000"),
        ),
        "response" => (
            "local-link multicast answer or announcement received from a responder",
            Some("response flags 0x8400"),
        ),
        "probe" => (
            "possible local-link probe; proposed record contents are not verified",
            Some("zero ID/flags, declared question/authority counts 1/1 or 3/4"),
        ),
        _ => return None,
    };
    summary(
        "discovery-path",
        operator_focus,
        typical_signal,
        None,
        None,
        None,
    )
}

pub(super) fn llmnr_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "query" => (
            "local-name-query-path",
            "LLMNR local-link name query from a host toward nearby responders",
            Some("QR=0 query on UDP/5355"),
        ),
        "response" => (
            "local-name-response-path",
            "LLMNR local-link name answer received from a responder",
            Some("QR=1 response on UDP/5355"),
        ),
        "error" => (
            "local-name-error-path",
            "LLMNR response carrying a local resolver error code",
            Some("QR=1 response with non-zero rcode"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn nbns_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "query" => (
            "legacy-local-name-query-path",
            "NetBIOS name query from a host toward nearby Windows-style name responders",
            Some("NBNS query on UDP/137"),
        ),
        "response" => (
            "legacy-local-name-response-path",
            "NetBIOS name answer received from a local name responder",
            Some("NBNS response on UDP/137"),
        ),
        "negative" => (
            "legacy-local-name-negative-path",
            "NetBIOS name response indicating lookup failure or refusal",
            Some("NBNS response with non-zero rcode"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn ssdp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (operator_focus, typical_signal) = match entry {
        "discovery" => (
            "SSDP M-SEARCH and a target-compatible response on the same client socket",
            Some("M-SEARCH / HTTP response"),
        ),
        "notify" => (
            "outbound SSDP alive or byebye advertisement header",
            Some("NOTIFY"),
        ),
        _ => return None,
    };
    summary(
        "discovery-path",
        operator_focus,
        typical_signal,
        None,
        None,
        None,
    )
}

pub(super) fn gtpu_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    if entry != "echo" {
        return None;
    }
    summary(
        "tunnel-liveness-path",
        "GTP-U Echo candidate pair on one socket, not proof of tunnel reachability",
        Some("UDP/2152 GTPv1-U Echo with zero TEID, matching sequence and response Recovery IE"),
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn coap_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "get" => (
            "constrained-resource-read-path",
            "CoAP GET request and content response for constrained resource reads",
            Some("CoAP GET + 2.05 Content"),
        ),
        "post" => (
            "constrained-resource-create-path",
            "CoAP POST request and created response for constrained resource writes",
            Some("CoAP POST + 2.01 Created"),
        ),
        "put" => (
            "constrained-resource-update-path",
            "CoAP PUT request and changed response for constrained resource updates",
            Some("CoAP PUT + 2.04 Changed"),
        ),
        "delete" => (
            "constrained-resource-delete-path",
            "CoAP DELETE request and deleted response for constrained resource removal",
            Some("CoAP DELETE + 2.02 Deleted"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn dhcp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "client" => (
            "lease-client-path",
            "DHCP client request and server reply posture on UDP ports 67/68",
            Some("DHCP client/server datagrams"),
        ),
        "discover" => (
            "lease-discovery-path",
            "DHCP discover and offer exchange before a lease is requested",
            Some("DHCPDISCOVER + DHCPOFFER"),
        ),
        "request" => (
            "lease-request-path",
            "DHCP request and acknowledgement exchange for lease acquisition or renewal",
            Some("DHCPREQUEST + DHCPACK"),
        ),
        "nak" => (
            "lease-denied-path",
            "DHCP server rejected a requested lease with a negative acknowledgement",
            Some("DHCPNAK"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn dhcpv6_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "solicit" => (
            "ipv6-lease-discovery-path",
            "DHCPv6 Solicit and Advertise exchange on UDP ports 546/547",
            Some("SOLICIT + ADVERTISE"),
        ),
        "request" => (
            "ipv6-lease-request-path",
            "DHCPv6 Request and Reply exchange for IPv6 lease acquisition",
            Some("REQUEST + REPLY"),
        ),
        "renew" => (
            "ipv6-lease-renew-path",
            "DHCPv6 Renew and matching Reply; lease extension is not inferred",
            Some("RENEW + REPLY"),
        ),
        "rebind" => (
            "ipv6-lease-rebind-path",
            "DHCPv6 Rebind and matching Reply; server takeover or lease extension is not inferred",
            Some("REBIND + REPLY"),
        ),
        "release" => (
            "ipv6-lease-release-path",
            "Outbound DHCPv6 Release attempt; server binding outcome is not inferred",
            Some("RELEASE"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

pub(super) fn ntp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    let (category, operator_focus, typical_signal) = match entry {
        "client" => (
            "time-client-path",
            "bounded NTPv3/v4 client and generic server-header candidates; a response may be unsynchronised or KoD",
            Some("client mode request + server mode response"),
        ),
        "query" => (
            "time-query-path",
            "bounded NTPv3/v4 probe and generic response candidates; no origin correlation or time-accuracy proof",
            Some("mode 3 request + mode 4 response"),
        ),
        "sync" => (
            "time-sync-path",
            "NTPv3/v4 time-reply candidate with usable LI/stratum and nonzero timestamps; not proof of clock discipline or accurate time",
            Some("client request + time-reply candidate"),
        ),
        _ => return None,
    };
    summary(
        category,
        operator_focus,
        typical_signal,
        None,
        None,
        Some("protocol_entry_signal"),
    )
}

// Keep these cases in one integration crate so Cargo compiles shared fixtures and links once.
#[path = "protocol_runtime_cases/observability_api_runtime_ir_tdd.rs"]
mod observability_api_runtime_ir_tdd;
#[path = "protocol_runtime_cases/package_fixture.rs"]
mod package_fixture;
#[path = "protocol_runtime_cases/rpc_protocol_runtime_ir_tdd.rs"]
mod rpc_protocol_runtime_ir_tdd;
#[path = "support/mod.rs"]
mod support;

#[path = "protocol_runtime_cases/access_proxy_protocol_runtime_ir_tdd.rs"]
mod access_proxy_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/broker_coordination_protocol_runtime_ir_tdd.rs"]
mod broker_coordination_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/cache_coordination_protocol_runtime_ir_tdd.rs"]
mod cache_coordination_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/control_fixture.rs"]
mod control_fixture;
#[path = "protocol_runtime_cases/database_protocol_runtime_ir_tdd.rs"]
mod database_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/dhcpv6_protocol_runtime_ir_tdd.rs"]
mod dhcpv6_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/discovery_protocol_runtime_ir_tdd.rs"]
mod discovery_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/document_store_protocol_runtime_ir_tdd.rs"]
mod document_store_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/identity_access_protocol_runtime_ir_tdd.rs"]
mod identity_access_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/identity_udp_protocol_runtime_ir_tdd.rs"]
mod identity_udp_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/link_control_protocol_runtime_ir_tdd.rs"]
mod link_control_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/llmnr_protocol_runtime_ir_tdd.rs"]
mod llmnr_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/local_name_fixture.rs"]
mod local_name_fixture;
#[path = "protocol_runtime_cases/mail_protocol_runtime_ir_tdd.rs"]
mod mail_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/mailbox_auth_protocol_runtime_ir_tdd.rs"]
mod mailbox_auth_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/message_frame_protocol_runtime_ir_tdd.rs"]
mod message_frame_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/nbns_protocol_runtime_ir_tdd.rs"]
mod nbns_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/network_control_protocol_runtime_ir_tdd.rs"]
mod network_control_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/overlay_tunnel_protocol_runtime_ir_tdd.rs"]
mod overlay_tunnel_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/quic_http3_protocol_runtime_ir_tdd.rs"]
mod quic_http3_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/remote_storage_protocol_runtime_ir_tdd.rs"]
mod remote_storage_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/rip_protocol_runtime_ir_tdd.rs"]
mod rip_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/routing_packet_protocol_runtime_ir_tdd.rs"]
mod routing_packet_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/search_control_protocol_runtime_ir_tdd.rs"]
mod search_control_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/secure_tunnel_protocol_runtime_ir_tdd.rs"]
mod secure_tunnel_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/session_control_media_protocol_runtime_ir_tdd.rs"]
mod session_control_media_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/snmp_protocol_runtime_ir_tdd.rs"]
mod snmp_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/socks5_frame_protocol_runtime_ir_tdd.rs"]
mod socks5_frame_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/stream_messaging_protocol_runtime_ir_tdd.rs"]
mod stream_messaging_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/syslog_protocol_runtime_ir_tdd.rs"]
mod syslog_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/tftp_protocol_runtime_ir_tdd.rs"]
mod tftp_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/transport_web_protocol_runtime_ir_tdd.rs"]
mod transport_web_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/tunnel_packet_protocol_runtime_ir_tdd.rs"]
mod tunnel_packet_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/tunnel_session_protocol_runtime_ir_tdd.rs"]
mod tunnel_session_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/udp_control_protocol_runtime_ir_tdd.rs"]
mod udp_control_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/udp_message_protocol_runtime_ir_tdd.rs"]
mod udp_message_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/web_evidence_protocol_runtime_ir_tdd.rs"]
mod web_evidence_protocol_runtime_ir_tdd;
#[path = "protocol_runtime_cases/web_observability_protocol_runtime_ir_tdd.rs"]
mod web_observability_protocol_runtime_ir_tdd;

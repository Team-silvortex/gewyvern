// Sparse DHCPv4 facts: BOOTP op/htype, magic cookie, leading option 53.
pub fn dhcp_lease_bytes(op: u8, message_type: u8) -> [(u16, u8); 9] {
    [
        (0, op),
        (1, 1),
        (236, 99),
        (237, 130),
        (238, 83),
        (239, 99),
        (240, 53),
        (241, 1),
        (242, message_type),
    ]
}

use super::control::packet;
use gewyvern::ledger::{FactEnvelope, FactKind, PacketDir};

// Header samples only. A declared frame length is not the prefix length.
pub fn socks(
    id: u64,
    cookie: u64,
    local: u16,
    dir: PacketDir,
    size: u32,
    header: &[u8],
) -> FactEnvelope {
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 6, header);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.local_port = Some(local);
    p.remote_port = Some(1080);
    p.tot_len = size + 40;
    p.tcp_flags = 0x18;
    fact
}

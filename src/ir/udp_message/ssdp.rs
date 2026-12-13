use super::{PacketDir, UdpMessageKind};

#[derive(Default)]
struct Fields<'a> {
    host: Option<&'a str>,
    man: Option<&'a str>,
    mx: Option<&'a str>,
    st: Option<&'a str>,
    nt: Option<&'a str>,
    nts: Option<&'a str>,
    usn: Option<&'a str>,
}

impl<'a> Fields<'a> {
    fn add(&mut self, line: &'a str) -> Option<()> {
        let (name, value) = line.split_once(':')?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
        {
            return None;
        }
        let value = value.trim_matches([' ', '\t']);
        for (label, slot) in [
            ("HOST", &mut self.host),
            ("MAN", &mut self.man),
            ("MX", &mut self.mx),
            ("ST", &mut self.st),
            ("NT", &mut self.nt),
            ("NTS", &mut self.nts),
            ("USN", &mut self.usn),
        ] {
            if name.eq_ignore_ascii_case(label) {
                if value.is_empty() || slot.replace(value).is_some() {
                    return None;
                }
                break;
            }
        }
        Some(())
    }

    fn multicast(&self, ipv6: bool) -> bool {
        self.host.is_some_and(|host| {
            if ipv6 {
                host.eq_ignore_ascii_case("[ff02::c]:1900")
            } else {
                host == "239.255.255.250:1900"
            }
        })
    }
}

fn specific(st: &str) -> bool {
    st == "upnp:rootdevice"
        || ["uuid:", "urn:"].iter().any(|prefix| {
            st.strip_prefix(prefix)
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_graphic()))
        })
}

fn advertisement(target: &str, usn: &str) -> bool {
    let Some(id) = usn.strip_prefix("uuid:") else {
        return false;
    };
    if !specific(target) || id.is_empty() || !id.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    if target.starts_with("uuid:") {
        return target == usn && !id.contains("::");
    }
    id.split_once("::")
        .is_some_and(|(uuid, suffix)| !uuid.is_empty() && suffix == target)
}

// UPnP Device Architecture, section 1. Require a complete header block
// and the identifying fields, not every product/advertisement attribute.
pub(super) fn target(
    kind: UdpMessageKind,
    dir: PacketDir,
    ipv6: bool,
    bytes: &[u8],
) -> Option<&[u8]> {
    let header = std::str::from_utf8(bytes).ok()?.strip_suffix("\r\n\r\n")?;
    let mut lines = header.split("\r\n");
    let start = lines.next()?;
    let mut h = Fields::default();
    for line in lines {
        h.add(line)?;
    }
    match (kind, dir, start) {
        (UdpMessageKind::SsdpDiscovery, PacketDir::Egress, "M-SEARCH * HTTP/1.1") => {
            let st = h.st?;
            let mx = h.mx?;
            (h.multicast(ipv6)
                && h.man? == "\"ssdp:discover\""
                && mx.bytes().all(|b| b.is_ascii_digit())
                && mx.parse::<u32>().ok()? > 0
                && (st == "ssdp:all" || specific(st)))
            .then_some(st.as_bytes())
        }
        (UdpMessageKind::SsdpDiscovery, PacketDir::Ingress, "HTTP/1.1 200 OK") => {
            let st = h.st?;
            advertisement(st, h.usn?).then_some(st.as_bytes())
        }
        (UdpMessageKind::SsdpNotify, PacketDir::Egress, "NOTIFY * HTTP/1.1") => (h.multicast(ipv6)
            && advertisement(h.nt?, h.usn?)
            && matches!(h.nts?, "ssdp:alive" | "ssdp:byebye"))
        .then_some(&[]),
        _ => None,
    }
}

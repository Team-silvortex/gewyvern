// RFC 2661. Recognize a leading control message, not an empty ZLB ACK.
pub(super) fn control(bytes: &[u8], len: usize) -> bool {
    let [0xc8, 2, hi, lo, th, tl, sh, sl, _, _, _, _, avps @ ..] = bytes else {
        return false;
    };
    let [0x80, 8, 0, 0, 0, 0, 0, ty, remaining @ ..] = avps else {
        return false;
    };
    // Only SCCRQ starts without a tunnel ID. Tunnel-level messages
    // do not address an individual session.
    if len != bytes.len()
        || usize::from(u16::from_be_bytes([*hi, *lo])) != len
        || !matches!(*ty, 1..=4 | 6..=12 | 14..=16)
        || (*ty == 1) != (*th == 0 && *tl == 0)
        || (*ty <= 6 && (*sh != 0 || *sl != 0))
    {
        return false;
    }
    // Only inspect framing. AVP values and session state are not interpreted.
    let mut tail = remaining;
    while !tail.is_empty() {
        let [flags, low, vendor_hi, vendor_lo, attr_hi, attr_lo, ..] = tail else {
            return false;
        };
        let size = usize::from(u16::from_be_bytes([flags & 3, *low]));
        if flags & 0x3c != 0
            || size < 6
            || size > tail.len()
            || *vendor_hi | *vendor_lo | *attr_hi | *attr_lo == 0
        {
            return false;
        }
        tail = &tail[size..];
    }
    true
}

pub(super) fn session(bytes: &[u8], len: usize) -> bool {
    let [flags, 2, remaining @ ..] = bytes else {
        return false;
    };
    // Only L, S, O and P may be set in this data-header subset.
    if flags & !0x4b != 0 {
        return false;
    }
    let mut tail = remaining;
    if flags & 0x40 != 0 {
        let [hi, lo, rest @ ..] = tail else {
            return false;
        };
        if usize::from(u16::from_be_bytes([*hi, *lo])) != len {
            return false;
        }
        tail = rest;
    }
    let [th, tl, sh, sl, rest @ ..] = tail else {
        return false;
    };
    if th | tl == 0 || sh | sl == 0 {
        return false;
    }
    tail = rest;
    if flags & 8 != 0 {
        let Some(rest) = tail.get(4..) else {
            return false;
        };
        tail = rest;
    }
    if flags & 2 != 0 {
        let [hi, lo, rest @ ..] = tail else {
            return false;
        };
        let offset = usize::from(u16::from_be_bytes([*hi, *lo]));
        let Some(payload) = rest.get(offset..) else {
            return false;
        };
        tail = payload;
    }
    super::ppp(tail)
}

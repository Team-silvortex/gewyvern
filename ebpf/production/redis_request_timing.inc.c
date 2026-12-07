/* One complete RESP2 bulk-array request per skb. Keep only allowlisted IDs.
 * Ambiguity latches for this socket; never attempt to resynchronize by content. */
static __always_inline int number(struct cursor *c, __u8 tag, __u32 *value) {
    __u8 ch;
    __u32 n = 0;
    if (c->at >= c->end || bpf_skb_load_bytes(c->skb, c->at++, &ch, 1) || ch != tag) return 0;
    for (__u32 i = 0; i < 6; i++) {
        if (c->at >= c->end || bpf_skb_load_bytes(c->skb, c->at++, &ch, 1)) return 0;
        if (ch == '\r' && i) {
            if (c->at >= c->end || bpf_skb_load_bytes(c->skb, c->at++, &ch, 1) || ch != '\n') return 0;
            *value = n;
            return 1;
        }
        if (ch < '0' || ch > '9') return 0;
        n = n * 10 + ch - '0';
    }
    return 0;
}

static __always_inline __u32 command_id(struct cursor *c, __u32 len) {
    __u8 s[5] = {};
    if (len == 3) {
        if (bpf_skb_load_bytes(c->skb, c->at, s, 3)) return 0;
    } else if (len == 4) {
        if (bpf_skb_load_bytes(c->skb, c->at, s, 4)) return 0;
    } else if (len == 5) {
        if (bpf_skb_load_bytes(c->skb, c->at, s, 5)) return 0;
    } else return 0;
    for (int i = 0; i < 5; i++) s[i] |= 32;
    if (len == 3 && s[0]=='g' && s[1]=='e' && s[2]=='t') return 1;
    if (len == 4 && s[0]=='a' && s[1]=='u' && s[2]=='t' && s[3]=='h') return 2;
    if (len == 4 && s[0]=='p' && s[1]=='i' && s[2]=='n' && s[3]=='g') return 3;
    if (len == 5 && s[0]=='b' && s[2]=='p' && s[3]=='o' && s[4]=='p') {
        if (s[1]=='l') return 4;
        if (s[1]=='r') return 5;
    }
    return 0;
}

static __always_inline long request_arg(__u32 i, struct cursor *c) {
    struct resp *r = c->r;
    __u32 n = 0, slot = r->count;
    __u8 crlf[2];
    if (r->withheld) goto stop;
    if (slot >= 8) { r->withheld = 3; goto stop; }
    if (!i) {
        c->started = bpf_ktime_get_ns();
        if (!number(c, '*', &c->args) || !c->args || c->args > 8) goto unframed;
    }
    if (!number(c, '$', &n) || c->at > c->end || n + 2 > c->end - c->at) goto unframed;
    if (!i && !(c->command = command_id(c, n))) { r->withheld = 2; goto stop; }
    c->at += n;
    if (bpf_skb_load_bytes(c->skb, c->at, crlf, 2) || crlf[0]!='\r' || crlf[1]!='\n') goto unframed;
    c->at += 2;
    if (i + 1 < c->args) {
        if (c->at == c->end) goto unframed;
        return 0;
    }
    if (c->at != c->end) goto unframed;
    r->items[slot] = c->command;
    r->times[slot] = c->started;
    r->count = slot + 1;
    return 1;
unframed:
    r->withheld = 1;
stop:
    c->at = c->end;
    return 1;
}

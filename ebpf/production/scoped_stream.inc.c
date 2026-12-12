/* The including protocol parser supplies step() and its flow layout. */
#ifndef STREAM_REPLY_COUNT
#define STREAM_REPLY_COUNT(r) ((r)->count)
#endif
#ifndef STREAM_STEP_LIMIT
#define STREAM_STEP_LIMIT 512
#endif
#ifndef STREAM_RUN_LOOP
#define STREAM_RUN_LOOP(c) bpf_loop(STREAM_STEP_LIMIT, step, c, 0)
#endif
struct counts { __u64 no_origin, no_cookie, capacity, invalid; };
_Static_assert(sizeof(struct counts) == 32, "TCP counters ABI");
struct {
    __uint(type, BPF_MAP_TYPE_HASH);
    __uint(max_entries, 64);
    __type(key, __u64);
    __type(value, struct STREAM_ROW);
} flows SEC(".maps");
#ifdef STREAM_EGRESS
typeof(flows) client_flows SEC(".maps");
#endif
struct {
    __uint(type, BPF_MAP_TYPE_ARRAY);
    __uint(max_entries, 1);
    __type(key, __u32);
    __type(value, struct counts);
} counts SEC(".maps");
static __always_inline __u16 be16(const __u8 *p) { return ((__u16)p[0] << 8) | p[1]; }
static __always_inline __u32 be32(const __u8 *p) { return ((__u32)be16(p) << 16) | be16(p + 2); }

#ifndef STREAM_INSERT_ATTR
#define STREAM_INSERT_ATTR __always_inline
#endif
#ifdef STREAM_ANCHOR_SCRATCH
/* This zero-initialized template is never used as a live flow. Updates copy
 * it into the hash map; only the three anchor fields ever change here. */
struct {
    __uint(type, BPF_MAP_TYPE_PERCPU_ARRAY);
    __uint(max_entries, 1);
    __type(key, __u32);
    __type(value, struct STREAM_ROW);
} anchor_scratch SEC(".maps");
#endif
static STREAM_INSERT_ATTR long insert_anchor(void *map, __u64 cookie, __u32 origin, __u16 port) {
#ifdef STREAM_ANCHOR_SCRATCH
    __u32 zero = 0;
    struct STREAM_ROW *start = bpf_map_lookup_elem(&anchor_scratch, &zero);
    if (!start) return -1;
    start->origin = start->next = origin;
    start->port = port;
    return bpf_map_update_elem(map, &cookie, start, BPF_NOEXIST);
#else
    struct STREAM_ROW start = {.origin = origin, .next = origin, .port = port};
    return bpf_map_update_elem(map, &cookie, &start, BPF_NOEXIST);
#endif
}

static __always_inline int stream_packets(struct __sk_buff *ctx, __u32 outbound) {
    __u8 ip[20], tcp[20];
    if (ctx->ifindex != 1 || bpf_skb_load_bytes(ctx, 0, ip, 20) || ip[0] >> 4 != 4 ||
        ip[9] != 6 || ip[12] != 127 || ip[16] != 127 || (be16(ip+6) & 0x3fff)) return 1;
    __u32 ihl = (ip[0] & 15) * 4;
    if (ihl < 20 || bpf_skb_load_bytes(ctx, ihl, tcp, 20) ||
        be16(outbound ? tcp+2 : tcp) != STREAM_PORT) return 1;
    __u32 zero = 0;
    struct counts *stats = bpf_map_lookup_elem(&counts, &zero);
    if (!stats) return 1;
    __u32 header = ihl + (tcp[12] >> 4) * 4, total = be16(ip+2);
    if ((tcp[12] >> 4) < 5 || total < header || total > ctx->len) goto invalid;
    __u32 len = total - header, seq = be32(tcp+4), flags = tcp[13];
    int anchor = (flags & 0x17) == (outbound ? 0x02 : 0x12);
    if (!len && !anchor && !(flags & 5)) return 1;
    __u64 cookie = bpf_get_socket_cookie(ctx);
    if (!cookie) { __sync_fetch_and_add(&stats->no_cookie, 1); return 1; }
    void *map = &flows;
#ifdef STREAM_EGRESS
    if (outbound) map = &client_flows;
#endif
    struct STREAM_ROW *r = bpf_map_lookup_elem(map, &cookie);
    if (anchor) {
        if (len) goto invalid;
        if (!r) {
            if (!insert_anchor(map, cookie, seq+1, be16(outbound ? tcp : tcp+2))) return 1;
            r = bpf_map_lookup_elem(map, &cookie);
            if (!r) { __sync_fetch_and_add(&stats->capacity, 1); return 1; }
        }
        if (r->origin != seq+1) __sync_fetch_and_or(&r->raced, 1);
        return 1;
    }
    if (!r) { if (len) __sync_fetch_and_add(&stats->no_origin, 1); return 1; }
    if (__sync_val_compare_and_swap(&r->busy, 0, 1)) {
        __sync_fetch_and_or(&r->raced, 1);
        return 1;
    }
    /* A retransmitted empty FIN carries no stream bytes. next excludes the FIN. */
    int repeated_fin = outbound && r->closed == 1 && flags == 0x11 && !len && seq == r->next;
    int skip = repeated_fin;
#ifdef STREAM_REPEATED_PAYLOAD
    if (outbound && len && !r->fault && !r->closed)
        skip = STREAM_REPEATED_PAYLOAD(ctx, r, seq, len, flags);
#endif
    if (!r->fault && !skip && (len || (flags & 1))) {
        if (r->closed || r->next != seq || (flags & 0x26) || !(flags & 0x10)) {
#ifdef STREAM_SEQUENCE_CONTEXT
            /* Snapshot the first rejected segment before closed/next can change. */
            STREAM_SEQUENCE_CONTEXT(r, seq - r->next, len, flags);
#endif
            r->fault = SEQUENCE;
        }
        else if (len) {
            struct cursor c = {.skb = ctx, .r = r, .at = header, .end = total};
#ifdef STREAM_EGRESS
            c.outbound = outbound;
#endif
#ifdef STREAM_CURSOR_ACK
            c.segment_start = header;
            c.ack = be32(tcp+8);
#endif
            __u32 before = STREAM_REPLY_COUNT(r);
            STREAM_RUN_LOOP(&c);
            if (!r->fault && c.at != total) r->fault = BUDGET;
#ifdef STREAM_PAYLOAD_PROGRESS
            /* Once per accepted payload, never on ACKs or empty FINs. */
            if (!r->fault) STREAM_PAYLOAD_PROGRESS(r);
#endif
            r->segments++;
            __u32 batch = STREAM_REPLY_COUNT(r) - before;
            if (batch > r->max_batch) r->max_batch = batch;
            r->next += len;
        }
#ifdef STREAM_ACCEPTED_FIN
        if (!r->fault && (flags & 5)==1) STREAM_ACCEPTED_FIN(r);
#endif
    }
    if (flags & 5) r->closed = flags & 5;
    __sync_fetch_and_and(&r->busy, 0);
    return 1;
invalid:
    __sync_fetch_and_add(&stats->invalid, 1);
    return 1;
}
SEC("cgroup_skb/ingress")
int STREAM_INGRESS(struct __sk_buff *ctx) { return stream_packets(ctx, 0); }
#ifdef STREAM_EGRESS
SEC("cgroup_skb/egress")
int STREAM_EGRESS(struct __sk_buff *ctx) { return stream_packets(ctx, 1); }
#endif
char LICENSE[] SEC("license") = "GPL";

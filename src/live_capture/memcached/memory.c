typedef uint16_t __u16;
/* INSERT PRODUCTION PARSER */

/* Only reply bytes in memory. None of the key, value or diagnostic text
 * below should be interpreted as a header, even across a segment cut. */
static char data[512];
static __u32 used;

static void frame(__u8 op, __u16 status, __u8 key, __u8 extras,
                  const char *body, __u8 len) {
    assert(used + 24 + len <= sizeof(data));
    unsigned char *p = (unsigned char *)data + used;
    p[0] = 0x81;
    p[1] = op;
    p[3] = key;
    p[4] = extras;
    p[6] = status >> 8;
    p[7] = status;
    p[11] = len;
    p[15] = 42;
    memcpy(p + 24, body, len);
    used += 24 + len;
}

static void feed(struct mc_flow *r, __u32 offset, __u32 length) {
    struct __sk_buff skb = {data + offset, length};
    struct cursor c = {.skb = &skb, .r = r, .end = length};
    __u32 before = r->frames;
    for (__u32 i = 0; i < 512 && !step(i, &c); ++i) {}
    assert(!r->fault && c.at == length);
    r->segments++;
    if (r->frames - before > r->max_batch) r->max_batch = r->frames - before;
}

static void dump(const struct mc_flow *r) {
    printf("{\"pos\":%u,\"left\":%u,\"stat_entries\":%u,\"segments\":%u,\"peak\":%u,\"items\":[",
           r->pos, r->left, r->stat_entries, r->segments, r->max_batch);
    for (__u32 i = 0; i < r->count; ++i) {
        const struct item *v = &r->items[i];
        printf("%s[%u,%u,%u,%u]", i ? "," : "", v->op, v->status, v->key_bytes, v->value_bytes);
    }
    puts("]}");
}

int main(void) {
    frame(9, 0, 0, 4, "FLAG", 4);
    frame(ADDQ, 2, 0, 0, "exists", 6);
    frame(DELETEQ, 1, 0, 0, "missing", 7);
    frame(GETKQ, 0, 3, 4, "FLAGkey\201\012\0\377x", 12);
    const __u32 split = used;
    frame(0, 1, 0, 0, "", 0);
    frame(10, 0, 0, 0, "", 0);
    frame(STAT, 0, 1, 0, "a1", 2);
    frame(STAT, 0, 1, 0, "b", 1);
    const __u32 unclosed = used;
    frame(STAT, 0, 0, 0, "", 0);
    frame(INCRQ, 6, 0, 0, "not numeric", 11);
    frame(SETQ, 0x1234, 0, 0, "other", 5);
    frame(VERSION, 0, 0, 0, "1.6", 3);

    struct mc_flow base = {0}, empty = {0}, prefix = {0}, stat = {0};
    feed(&base, 0, split);
    feed(&base, split, used - split);
    assert(base.frames == 12 && base.count == 10 && base.max_batch == 8);
    for (__u32 cut = 1; cut < used; ++cut) {
        struct mc_flow flow = {0};
        feed(&flow, 0, cut);
        feed(&flow, cut, used - cut);
        assert(!flow.pos && !flow.left && !flow.stat_entries);
        assert(flow.count == base.count && flow.frames == base.frames);
        assert(!memcmp(flow.items, base.items, sizeof(base.items)));
    }
    feed(&prefix, 0, used - 1);
    assert(prefix.count == 9 && prefix.left == 1);
    feed(&stat, 0, unclosed);
    assert(stat.count == 6 && stat.stat_entries == 2 && !stat.left && !stat.pos);
    dump(&base);
    dump(&empty);
    dump(&prefix);
    dump(&stat);
    return 0;
}

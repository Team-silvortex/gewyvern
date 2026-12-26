static __u64 now;
static __u64 bpf_ktime_get_ns(void) { return now; }
#define REDIS_TIMING 1
/* INSERT PRODUCTION PARSER */

static void feed(struct resp *r, int outbound, const char *p, __u32 n) {
    if (!n) return;
    struct __sk_buff skb = {p, n};
    struct cursor c = {.skb = &skb, .r = r, .end = n, .outbound = outbound};
    __u32 before = r->count;
    for (__u32 i = 0; i < 512 && !step(i, &c); i++) {}
    assert(!r->fault && c.at == n);
    r->segments++;
    if (r->count - before > r->max_batch) r->max_batch = r->count - before;
}

/* Only the numeric metadata needed by the producer's Rust renderers. */
static void dump(const struct resp *r) {
    printf("{\"state\":%u,\"segments\":%u,\"max_batch\":%u,\"withheld\":%u,\"items\":[",
           r->state, r->segments, r->max_batch, r->withheld);
    for (__u32 i = 0; i < r->count; i++) printf("%s%u", i ? "," : "", r->items[i]);
    printf("],\"times\":[");
    for (__u32 i = 0; i < 8; i++) printf("%s%llu", i ? "," : "", (unsigned long long)r->times[i]);
    puts("]}");
}

#define BINARY "$17\r\n-ERR \0\xff\r\ndata1234\r\n"
#define GET "*2\r\n$3\r\ngEt\r\n$1\r\nk\r\n"
#define PING "*1\r\n$4\r\nPING\r\n"
#define ERR "-ERR synthetic\r\n"
#define PONG "+PONG\r\n"
#define SEND(r, dir, s) feed(&(r), dir, s, sizeof(s) - 1)

int main(void) {
    static const char pipeline[] =
        "+OK\r\n" BINARY ERR "$0\r\n\r\n$-1\r\n"
        "*3\r\n" ERR "*2\r\n" ERR ":1\r\n$-1\r\n"
        "*0\r\n*-1\r\n:42\r\n" PONG;
    const __u32 size = sizeof(pipeline) - 1;
    struct resp whole = {0}, bytes = {0};
    SEND(whole, 0, pipeline);
    assert(whole.count == 10 && whole.state == TYPE);
    dump(&whole);
    for (__u32 at = 1; at < size; at++) {
        struct resp split = {0};
        feed(&split, 0, pipeline, at);
        feed(&split, 0, pipeline + at, size - at);
        assert(split.state == TYPE && split.count == whole.count);
        assert(!memcmp(split.items, whole.items, sizeof(whole.items)));
    }
    for (__u32 at = 0; at < size; at++) feed(&bytes, 0, pipeline + at, 1);
    assert(bytes.state == TYPE && bytes.count == whole.count);
    assert(!memcmp(bytes.items, whole.items, sizeof(whole.items)));

    struct resp rx = {0}, tx = {0};
#define EXCHANGE(q, a, ns) do { now++; SEND(tx, 1, q); now += ns; SEND(rx, 0, a); } while (0)
    EXCHANGE("*2\r\n$4\r\nAUTH\r\n$0\r\n\r\n", "+OK\r\n", 100);
    now++;
    SEND(tx, 1, GET);
    feed(&rx, 0, BINARY, sizeof(BINARY) - 2);
    assert(rx.state == BODY_LF && rx.count == 1);
    dump(&rx);
    now += 300;
    SEND(rx, 0, "\n");
    EXCHANGE(GET, ERR, 750);
    EXCHANGE(PING, PONG, 0);
    EXCHANGE("*3\r\n$5\r\nBLPOP\r\n$1\r\nk\r\n$1\r\n1\r\n", "*-1\r\n", 8200);
    EXCHANGE("*3\r\n$5\r\nBRPOP\r\n$1\r\nk\r\n$1\r\n1\r\n", "*2\r\n$1\r\nk\r\n" BINARY, 450);
    EXCHANGE("*2\r\n$4\r\nPING\r\n$0\r\n\r\n", "$0\r\n\r\n", 110);
    EXCHANGE(GET, "$-1\r\n", 500);
    dump(&rx);
    dump(&tx);

    struct resp batched_rx = {0}, batched_tx = {0};
    SEND(batched_tx, 1, GET GET);
    SEND(batched_tx, 1, PING);
    SEND(batched_rx, 0, BINARY ERR PONG);
    assert(batched_tx.withheld == 1 && batched_tx.count == 0);
    dump(&batched_rx);
    dump(&batched_tx);
    return 0;
}

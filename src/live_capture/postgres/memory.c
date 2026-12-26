/* INSERT PRODUCTION PARSER */

#define START "R\0\0\0\010\0\0\0\0"
#define READY(state) "Z\0\0\0\005" state
#define ERROR(code) "E\0\0\0\014C" code "\0\0"
#define NOTICE "N\0\0\0\014C23505\0\0"
#define ROW "D\0\0\0\017\0\001\0\0\0\00523505"
#define NOTIFY "A\0\0\0\020\0\0\0\001x\00023505\0"
#define FEED(r, data) feed(&(r), data, sizeof(data) - 1)

static void feed(struct pg_flow *r, const char *data, __u32 size) {
    struct __sk_buff skb = {data, size};
    struct cursor c = {.skb = &skb, .r = r, .end = size};
    for (__u32 i = 0; i < 512 && !step(i, &c); i++) {}
    assert(r->fault || c.at == size);
    r->segments++;
}

static void dump(const struct pg_flow *r) {
    printf("{\"state\":%u,\"fault\":%u,\"segments\":%u,\"items\":[",
           r->state, r->fault, r->segments);
    for (__u32 i = 0; i < r->count; i++) printf("%s%u", i ? "," : "", r->items[i]);
    puts("]}");
}

int main(void) {
    struct pg_flow backend = {0}, startup = {0}, unsupported = {0}, partial = {0};
    FEED(backend, START READY("I"));
    FEED(backend, READY("T") NOTICE);
    FEED(backend, ROW ERROR("22012"));
    FEED(backend, READY("E") ERROR("25P02"));
    FEED(backend, READY("E") READY("T"));
    FEED(backend, NOTIFY ROW READY("I"));
    assert(!backend.fault && backend.state == TAG && backend.count == 11);
    static const char all[] = START READY("I") READY("T") NOTICE ROW ERROR("22012")
        READY("E") ERROR("25P02") READY("E") READY("T") NOTIFY ROW READY("I");
    for (__u32 cut = 1; cut < sizeof(all) - 1; cut++) {
        struct pg_flow split = {0};
        feed(&split, all, cut);
        feed(&split, all + cut, sizeof(all) - 1 - cut);
        assert(!split.fault && split.state == TAG && split.count == backend.count);
        assert(!memcmp(backend.items, split.items, sizeof(backend.items)));
    }
    FEED(startup, ERROR("28P01"));
    FEED(unsupported, START READY("I"));
    FEED(unsupported, "1\0\0\0\004");
    assert(unsupported.fault == UNSUPPORTED);
    FEED(partial, START READY("I"));
    FEED(partial, "D\0\0\0\017\0");
    assert(!partial.fault && partial.state != TAG);
    dump(&backend);
    dump(&startup);
    dump(&unsupported);
    dump(&partial);
    return 0;
}

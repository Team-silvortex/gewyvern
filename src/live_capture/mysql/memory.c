/* INSERT PRODUCTION PARSER */

#define Z8 "\0\0\0\0\0\0\0\0"
#define HELLO_V10 "\042\0\0\0\012" Z8 Z8 Z8 Z8 "\0"
#define OK_PACKET(seq, status) "\007\0\0" seq "\0\0\0" status "\0\0\0"
#define LOGIN OK_PACKET("\002", "\002")
#define COLUMN_INFO "\001\0\0\001\001\026\0\0\002\003def" Z8 Z8 "\0\0"
#define END_PACKET(seq) "\005\0\0" seq "\376\0\0\002\0"
#define HEAD COLUMN_INFO END_PACKET("\003")
#define NULL_EMPTY "\001\0\0\004\373\001\0\0\005\0"
#define SHAPED "\012\0\0\006\011\377\050\004#42000"
#define ERROR_PACKET(seq, code, bucket) "\011\0\0" seq "\377" code "#" bucket
#define ERRORS ERROR_PACKET("\001", "\050\004", "42000") ERROR_PACKET("\001", "\025\004", "28000")
#define AFTER HEAD "\006\0\0\004\005after" END_PACKET("\005") OK_PACKET("\001", "\002")
#define FEED(r, data) feed(&(r), data, sizeof(data) - 1)

static void feed(struct my_flow *r, const char *data, __u32 size) {
    struct __sk_buff skb = {data, size};
    struct cursor c = {.skb = &skb, .r = r, .end = size};
    for (__u32 i = 0; i < 512 && !step(i, &c); i++) {}
    assert(r->fault || c.at == size);
    r->segments++;
}

static void dump(const struct my_flow *r) {
    printf("{\"phase\":%u,\"fault\":%u,\"segments\":%u,\"items\":[",
           r->phase, r->fault, r->segments);
    for (__u32 i = 0; i < r->count; i++) printf("%s%u", i ? "," : "", r->items[i]);
    puts("]}");
}

int main(void) {
    struct my_flow backend = {0}, denied = {0}, more = {0}, partial = {0}, waiting = {0};
    FEED(backend, HELLO_V10);
    FEED(backend, LOGIN);
    FEED(backend, HEAD NULL_EMPTY);
    FEED(backend, SHAPED END_PACKET("\007"));
    FEED(backend, ERRORS);
    FEED(backend, AFTER);
    assert(!backend.fault && backend.phase == FIRST && backend.count == 11);
    static const char all[] = HELLO_V10 LOGIN HEAD NULL_EMPTY SHAPED END_PACKET("\007") ERRORS AFTER;
    for (__u32 cut = 1; cut < sizeof(all) - 1; cut++) {
        struct my_flow split = {0};
        feed(&split, all, cut);
        feed(&split, all + cut, sizeof(all) - 1 - cut);
        assert(!split.fault && split.phase == FIRST && split.count == backend.count);
        assert(!memcmp(backend.items, split.items, sizeof(backend.items)));
    }
    FEED(denied, HELLO_V10);
    FEED(denied, ERROR_PACKET("\002", "\025\004", "28000"));
    assert(!denied.fault && denied.phase == DENIED);
    FEED(more, HELLO_V10 LOGIN);
    FEED(more, OK_PACKET("\001", "\012"));
    assert(more.fault == UNSUPPORTED);
    FEED(partial, HELLO_V10 LOGIN HEAD NULL_EMPTY);
    assert(!partial.fault && partial.phase == ROWS);
    dump(&backend);
    dump(&denied);
    dump(&more);
    dump(&partial);
    dump(&waiting);
    return 0;
}

#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

enum { SEQUENCE = 1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { SETQ = 0x11, ADDQ, REPLACEQ, DELETEQ, INCRQ, DECRQ, APPENDQ = 0x19, PREPENDQ = 0x1a };
enum { GETK = 0x0c, GETKQ = 0x0d, MAX_KEY_BYTES = 250 };
enum { TOUCH = 0x1c, GAT = 0x1d, GATQ = 0x1e };
struct item { __u8 op, key_bytes; __u16 status; __u32 value_bytes; };
struct mc_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault;
    __u32 pos, op, extras, key_len, status, length, left;
    __u32 count, closed, segments, max_batch;
    struct item items[32];
};
_Static_assert(sizeof(struct item) == 8, "Memcached event ABI");
_Static_assert(sizeof(struct mc_flow) == 336, "Memcached map ABI");
struct cursor { struct __sk_buff *skb; struct mc_flow *r; __u32 at, end; };

static __always_inline int unkeyed_read(__u32 op) {
    return op == 0 || op == 9 || op == GAT || op == GATQ;
}

static long step(__u32 index, void *data) {
    struct cursor *c = data;
    struct mc_flow *r = c->r;
    if (c->at >= c->end || r->fault) return 1;
    if (r->left) {
        /* Opaque, CAS and body are never inspected, even across an skb boundary. */
        __u32 n = c->end - c->at;
        if (n > r->left) n = r->left;
        c->at += n;
        r->left -= n;
        if (!r->left) {
            __u32 i = r->count;
            if (i >= 32) { r->fault = LIMIT; return 1; }
            int hit = !r->status && (unkeyed_read(r->op) || r->op == GETK || r->op == GETKQ);
            r->items[i].op = r->op;
            r->items[i].status = r->status;
            r->items[i].key_bytes = hit ? r->key_len : 0;
            r->items[i].value_bytes = hit ? r->length - 4 - r->key_len : 0;
            r->count = i + 1;
            r->pos = 0;
        }
        return 0;
    }
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb, c->at, &ch, 1)) { r->fault = READ_FAILURE; return 1; }
    c->at++;
    switch (r->pos++) {
    case 0:
        if (ch != 0x81) r->fault = UNSUPPORTED;
        break;
    case 1:
        switch (ch) {
        case 0: case 1: case 2: case 3: case 4: case 5: case 6: case 9: case 10: case 14: case 15:
        case GETK: case GETKQ: case SETQ: case ADDQ: case REPLACEQ: case DELETEQ: case INCRQ: case DECRQ:
        case APPENDQ: case PREPENDQ: case TOUCH: case GAT: case GATQ:
            r->op = ch; break;
        default: r->fault = UNSUPPORTED;
        }
        break;
    case 2: r->key_len = (__u32)ch << 8; break;
    case 3:
        r->key_len |= ch;
        if (r->key_len > MAX_KEY_BYTES || (r->key_len && r->op != GETK && r->op != GETKQ))
            r->fault = MALFORMED;
        break;
    case 5:
        if (ch) r->fault = MALFORMED;
        break;
    case 4: r->extras = ch; break;
    case 6: r->status = (__u32)ch << 8; break;
    case 7: r->status |= ch; break;
    case 8: r->length = ch; break;
    case 9: case 10: r->length = (r->length << 8) | ch; break;
    case 11: {
        __u32 length = (r->length << 8) | ch;
        if (length > 16 * 1024 * 1024) { r->fault = LIMIT; break; }
        if (r->op == GETK || r->op == GETKQ) {
            if (!r->status) {
                if (!r->key_len || r->extras != 4 || length < 4 + r->key_len) { r->fault = MALFORMED; break; }
            } else if (r->extras || (r->key_len && (r->status != 1 || length != r->key_len))) {
                /* A keyed miss may echo only the key. Unkeyed error text is opaque. */
                r->fault = MALFORMED; break;
            }
        } else if (!r->status && unkeyed_read(r->op)) {
            if (r->extras != 4 || length < 4) { r->fault = MALFORMED; break; }
        } else if (!r->status && r->op == TOUCH) {
            /* Memcached returns the four flags, but no value, even for a nonempty item. */
            if (r->extras != 4 || length != 4) { r->fault = MALFORMED; break; }
        } else if (!r->status && (r->op == 5 || r->op == 6 || r->op == INCRQ || r->op == DECRQ)) {
            /* The successful reply is one u64. Skip it; never retain the counter. */
            if (r->extras || length != 8) { r->fault = MALFORMED; break; }
        } else if (r->extras || (!r->status && length)) { r->fault = MALFORMED; break; }
        r->length = length;
        r->left = 12 + length;
        break;
    }
    default: r->fault = MALFORMED;
    }
    return 0;
}
#define STREAM_ROW mc_flow
#define STREAM_INGRESS mc_binary_in
#define STREAM_PORT MC_PORT
#include "scoped_stream.inc.c"

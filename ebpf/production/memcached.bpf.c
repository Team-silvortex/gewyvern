#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

enum { SEQUENCE = 1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { SETQ = 0x11, ADDQ, REPLACEQ, DELETEQ, INCRQ, DECRQ, APPENDQ = 0x19, PREPENDQ = 0x1a };
enum { GETK = 0x0c, GETKQ = 0x0d, MAX_KEY_BYTES = 250 };
enum { FLUSH = 0x08, FLUSHQ = 0x18 };
enum { QUIT = 0x07, QUITQ = 0x17 };
enum { VERSION = 0x0b, STAT = 0x10, MAX_STAT_ENTRIES = 4096 };
enum { TOUCH = 0x1c, GAT = 0x1d, GATQ = 0x1e };
struct item { __u8 op, key_bytes; __u16 status; __u32 value_bytes; };
struct mc_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault;
    __u32 pos, op, extras, key_len, status, length, left;
    __u32 count, closed, segments, max_batch;
    __u32 frames, stat_entries, stat_id, frame_id;
    struct item items[32];
};
_Static_assert(sizeof(struct item) == 8, "Memcached event ABI");
_Static_assert(sizeof(struct mc_flow) == 352, "Memcached map ABI");
struct cursor { struct __sk_buff *skb; struct mc_flow *r; __u32 at, end; };

static __always_inline int unkeyed_read(__u32 op) {
    return op == 0 || op == 9 || op == GAT || op == GATQ;
}

static __always_inline int stat_shape(struct mc_flow *r) {
    if (r->length > 16 * 1024 * 1024) { r->fault = LIMIT; return 0; }
    if (r->extras || (r->status ? r->key_len != 0 :
        (r->key_len > r->length || (!r->key_len && r->length)))) {
        r->fault = MALFORMED; return 0;
    }
    return 1;
}
static __always_inline void stat_body(struct mc_flow *r, __u32 id) {
    if (r->stat_entries && r->stat_id != id) { r->fault = MALFORMED; return; }
    r->stat_id = id;
    r->left = 8 + r->length; /* Skip CAS and the entire body, including the stat name. */
}

static long step(__u32 index, void *data) {
    struct cursor *c = data;
    struct mc_flow *r = c->r;
    if (c->at >= c->end || r->fault) return 1;
    if (r->left) {
        /* Skip the remaining header and body, even across an skb boundary. */
        __u32 n = c->end - c->at;
        if (n > r->left) n = r->left;
        c->at += n;
        r->left -= n;
        if (!r->left) {
            r->frames++;
            r->pos = 0;
            if (r->op == STAT && !r->status && r->key_len) {
                if (r->stat_entries >= MAX_STAT_ENTRIES) { r->fault = LIMIT; return 1; }
                r->stat_entries++;
                return 0;
            }
            __u32 i = r->count;
            if (i >= 32) { r->fault = LIMIT; return 1; }
            int hit = !r->status && (unkeyed_read(r->op) || r->op == GETK || r->op == GETKQ);
            r->items[i].op = r->op;
            r->items[i].status = r->status;
            r->items[i].key_bytes = hit ? r->key_len : 0;
            r->items[i].value_bytes = hit ? r->length - 4 - r->key_len : 0;
            if (r->op == STAT) {
                if (!r->status) r->items[i].value_bytes = r->stat_entries;
                r->stat_entries = r->stat_id = 0;
            }
            r->count = i + 1;
        }
        return 0;
    }
    /* A real STAT batch often coalesces more headers than the bytewise loop budget. */
    if (r->stat_entries && !r->pos && c->end - c->at >= 16) {
        __u8 h[16];
        if (bpf_skb_load_bytes(c->skb, c->at, h, sizeof(h))) { r->fault = READ_FAILURE; return 1; }
        if (h[0] != 0x81 || h[1] != STAT || h[5]) { r->fault = MALFORMED; return 1; }
        r->key_len = ((__u32)h[2] << 8) | h[3];
        r->extras = h[4];
        r->status = ((__u32)h[6] << 8) | h[7];
        r->length = ((__u32)h[8] << 24) | ((__u32)h[9] << 16) | ((__u32)h[10] << 8) | h[11];
        if (!stat_shape(r)) return 1;
        stat_body(r, ((__u32)h[12] << 24) | ((__u32)h[13] << 16) | ((__u32)h[14] << 8) | h[15]);
        c->at += 16;
        return 0;
    }
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb, c->at, &ch, 1)) { r->fault = READ_FAILURE; return 1; }
    c->at++;
    switch (r->pos++) {
    case 0:
        if (ch != 0x81) r->fault = r->stat_entries ? MALFORMED : UNSUPPORTED;
        break;
    case 1:
        if (r->stat_entries && ch != STAT) { r->fault = MALFORMED; break; }
        switch (ch) {
        case 0: case 1: case 2: case 3: case 4: case 5: case 6: case 9: case 10: case 14: case 15:
        case GETK: case GETKQ: case SETQ: case ADDQ: case REPLACEQ: case DELETEQ: case INCRQ: case DECRQ:
        case QUIT: case QUITQ:
        case APPENDQ: case PREPENDQ: case TOUCH: case GAT: case GATQ: case FLUSH: case FLUSHQ: case VERSION: case STAT:
            r->op = ch; break;
        default: r->fault = UNSUPPORTED;
        }
        break;
    case 2: r->key_len = (__u32)ch << 8; break;
    case 3:
        r->key_len |= ch;
        if (r->op != STAT && (r->key_len > MAX_KEY_BYTES || (r->key_len && r->op != GETK && r->op != GETKQ)))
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
        if (r->op == STAT) {
            r->length = length;
            stat_shape(r);
            break; /* Read the opaque ID before skipping this frame. */
        } else if (!r->status && r->op == VERSION) {
            if (r->extras || !length) { r->fault = MALFORMED; break; }
        } else if (r->op == GETK || r->op == GETKQ) {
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
    case 12: r->frame_id = ch; break;
    case 13: case 14: r->frame_id = (r->frame_id << 8) | ch; break;
    case 15:
        stat_body(r, (r->frame_id << 8) | ch);
        r->frame_id = 0;
        break;
    default: r->fault = MALFORMED;
    }
    return 0;
}
#define STREAM_ROW mc_flow
#define STREAM_REPLY_COUNT(r) ((r)->frames)
#define STREAM_INGRESS mc_binary_in
#define STREAM_PORT MC_PORT
#include "scoped_stream.inc.c"

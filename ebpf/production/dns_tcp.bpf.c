#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { LENGTH_HI, LENGTH_LO, HEADER, LABEL, SKIP_LABEL, QUESTION_TAIL, REST };
struct dns_item { __u16 id, length; __u32 flags, question; };
_Static_assert(sizeof(struct dns_item)==12, "DNS TCP item ABI");
struct dns_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault, state, length, left, pos, skip, name_bytes, id, flags;
    __u32 count, closed, segments, max_batch;
    struct dns_item items[24];
};
_Static_assert(sizeof(struct dns_flow)==368, "DNS TCP map ABI");
struct cursor { struct __sk_buff *skb; struct dns_flow *r; __u32 at, end, outbound; };

static __always_inline void complete(struct dns_flow *r) {
    __u32 i=r->count;
    if (i>=24) { r->fault=LIMIT; return; }
    r->items[i]=(struct dns_item){.id=r->id,.length=r->length,.flags=r->flags,.question=r->pos};
    r->count=i+1; r->state=LENGTH_HI;
}
static long step(__u32 index, void *data) {
    struct cursor *c=data; struct dns_flow *r=c->r;
    if (r->fault || c->at>=c->end) return 1;
    /* Skip names and all resource records without loading their contents. */
    if (r->state==SKIP_LABEL || r->state==REST) {
        __u32 n=c->end-c->at;
        if (n>r->skip) n=r->skip;
        c->at+=n; r->left-=n; r->skip-=n;
        if (!r->skip) {
            if (r->state==SKIP_LABEL) r->state=LABEL;
            else complete(r);
        }
        return 0;
    }
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb,c->at,&ch,1)) { r->fault=READ_FAILURE; return 1; }
    c->at++;
    switch (r->state) {
    case LENGTH_HI: r->length=(__u32)ch<<8; r->state=LENGTH_LO; break;
    case LENGTH_LO:
        r->length|=ch;
        if (r->length<17) goto malformed;
        r->left=r->length; r->pos=r->name_bytes=0; r->state=HEADER; break;
    case HEADER:
        r->left--;
        switch (r->pos++) {
        case 0: r->id=(__u32)ch<<8; break;
        case 1: r->id|=ch; break;
        case 2:
            if ((ch>>7)==c->outbound || (ch&0x78)) goto unsupported;
            r->flags=(__u32)(ch&2)<<7; break;
        case 3: r->flags|=ch&15; break;
        case 4: if (ch!=0) goto unsupported; break;
        case 5: if (ch!=1) goto unsupported; break;
        case 11: r->state=LABEL; break;
        }
        break;
    case LABEL:
        r->left--;
        if (ch>63) goto unsupported;
        if ((r->name_bytes+=ch+1)>255 || r->left<(ch ? (__u32)ch+5 : 4U)) goto malformed;
        if (!ch) r->pos=0;
        r->skip=ch ? ch : 4;
        r->state=ch ? SKIP_LABEL : QUESTION_TAIL; break;
    case QUESTION_TAIL:
        /* After the root label, pos holds QTYPE:QCLASS in network byte order. */
        r->pos=(r->pos<<8)|ch;
        r->left--;
        if (!--r->skip) {
            if (!r->left) complete(r);
            else { r->state=REST; r->skip=r->left; }
        }
        break;
    default: goto malformed;
    }
    return 0;
unsupported: r->fault=UNSUPPORTED; return 1;
malformed: r->fault=MALFORMED; return 1;
}
#define STREAM_ROW dns_flow
#define STREAM_INGRESS dns_tcp_in
#define STREAM_EGRESS dns_tcp_out
#define STREAM_PORT DNS_TCP_PORT
#include "scoped_stream.inc.c"

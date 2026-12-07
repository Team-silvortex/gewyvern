#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

/* Broker ingress only. The map stores parser progress and completed lengths, not wire strings. */
enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { START, VERB, SEPARATOR, TEXT, FIELDS, LINE_LF, BODY, BODY_CR, BODY_LF, HEADER };
enum { INFO=0x494e464f, MSG=0x4d5347, PING=0x50494e47, PONG=0x504f4e47,
       OK=0x2b4f4b, ERR=0x2d455252, HMSG=0x484d5347 };
#define MAX_BODY (1024U * 1024)
/* One length-only event: 11 bits for header size, 21 for total size. */
#define MAX_HEADER 2047U
struct nats_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault, state, greeted, op, shift, line_bytes;
    __u32 fields, in_token, number, non_decimal, text_seen, brace, left;
    __u32 header, header_at, header_crlf;
    __u32 count, closed, segments, max_batch, items[32];
};
_Static_assert(sizeof(struct nats_flow)==240, "NATS map ABI");
struct cursor { struct __sk_buff *skb; struct nats_flow *r; __u32 at, end; };

static long step(__u32 index, void *data) {
    struct cursor *c=data; struct nats_flow *r=c->r;
    if (c->at>=c->end || r->fault) return 1;
    if (r->state==BODY) {
        __u32 n=c->end-c->at;
        if (n>r->left) n=r->left;
        c->at+=n; r->left-=n;
        if (!r->left) r->state=BODY_CR;
        return 0;
    }
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb,c->at,&ch,1)) { r->fault=READ_FAILURE; return 1; }
    c->at++;
    __u32 space=ch==' ' || ch=='\t';
    __u8 upper=(ch>='a' && ch<='z') ? ch-32 : ch;
    if (r->state==START) r->line_bytes=0;
    if (r->state<=LINE_LF && ++r->line_bytes>1024) { r->fault=LIMIT; return 1; }
    switch (r->state) {
    case START:
        if (!r->greeted && upper!='I') goto unsupported;
        r->shift=16;
        switch (upper) {
        case 'I': r->op=INFO; break;
        case 'P': r->op=PING; break;
        case '-': r->op=ERR; break;
        case '+': r->op=OK; r->shift=8; break;
        case 'M': r->op=MSG; r->shift=8; break;
        case 'H': r->op=HMSG; break;
        default: goto unsupported;
        }
        r->state=VERB; break;
    case VERB:
        if (r->op==PING && r->shift==16 && upper=='O') r->op=PONG;
        if (((r->op>>(r->shift&31))&255)!=upper) goto unsupported;
        if (r->shift) r->shift-=8; else r->state=SEPARATOR;
        break;
    case SEPARATOR:
        if (r->op==INFO || r->op==ERR || r->op==MSG || r->op==HMSG) {
            if (!space) goto malformed;
            r->fields=r->in_token=r->text_seen=r->brace=0;
            r->header=0;
            r->state=(r->op==MSG || r->op==HMSG) ? FIELDS : TEXT;
        } else {
            if (ch!='\r') goto malformed;
            r->state=LINE_LF;
        }
        break;
    case TEXT:
        if (ch=='\r') {
            if (!r->text_seen || (r->op==INFO && !r->brace)) goto malformed;
            r->state=LINE_LF;
        } else if (!space) {
            if (ch<32 || (!r->text_seen && r->op==INFO && ch!='{')) goto malformed;
            r->text_seen=1; r->brace=ch=='}';
        }
        break;
    case FIELDS:
        if (ch=='\r') {
            if (!r->in_token || r->fields<(r->op==HMSG ? 4U : 3U) || r->non_decimal) goto malformed;
            if (r->op==HMSG && (r->header<12 || r->header>r->number)) goto malformed;
            if (r->header>MAX_HEADER) { r->fault=LIMIT; return 1; }
            if (r->number>MAX_BODY) { r->fault=LIMIT; return 1; }
            r->state=LINE_LF; break;
        }
        if (space) { r->in_token=0; break; }
        if (ch<33 || ch==127) goto malformed;
        if (!r->in_token) {
            if (++r->fields>(r->op==HMSG ? 5U : 4U)) goto malformed;
            /* Only the penultimate HMSG token is header size: a reply-to can be numeric. */
            if (r->op==HMSG && r->fields>=4) r->header=r->non_decimal ? ~0U : r->number;
            r->in_token=1; r->number=r->non_decimal=0;
        }
        /* Only the final token is the size. Token three may instead be reply-to. */
        if (r->fields>=3) {
            if (ch<'0' || ch>'9') r->non_decimal=1;
            else if (!r->non_decimal && r->number<=MAX_BODY) r->number=r->number*10+ch-'0';
        }
        break;
    case LINE_LF:
        if (ch!='\n') goto malformed;
        if (r->op==MSG || r->op==HMSG) {
            r->left=r->number-r->header;
            r->header_at=r->header_crlf=0;
            r->state=r->header ? HEADER : r->left ? BODY : BODY_CR;
        } else { if (r->op==INFO) r->greeted=1; r->state=START; }
        break;
    case HEADER: {
        __u32 n=r->header_at++;
        /* "NATS/1.0"; check the envelope without keeping names, values or status text. */
        if (n<8 && ch!=((0x302e312f5354414eULL>>((n&7)*8))&255)) goto malformed;
        if (n==8 && ch!='\r' && ch!=' ') goto malformed;
        __u32 prev=r->header_crlf;
        if (prev==1 || prev==3) {
            if (ch!='\n') goto malformed;
            r->header_crlf=2;
        } else {
            if (ch=='\n') goto malformed;
            r->header_crlf=ch=='\r' ? (prev==2 ? 3 : 1) : 0;
        }
        /* The first empty line must end at exactly the declared header boundary. */
        if ((prev==3)!=(r->header_at==r->header)) goto malformed;
        if (prev==3) r->state=r->left ? BODY : BODY_CR;
        break;
    }
    case BODY_CR:
        if (ch!='\r') goto malformed;
        r->state=BODY_LF; break;
    case BODY_LF: {
        if (ch!='\n') goto malformed;
        __u32 i=r->count;
        if (i>=32) { r->fault=LIMIT; return 1; }
        r->items[i]=(r->header<<21)|r->number; r->count=i+1; r->state=START; break;
    }
    default: goto malformed;
    }
    return 0;
unsupported: r->fault=UNSUPPORTED; return 1;
malformed: r->fault=MALFORMED; return 1;
}
#define STREAM_ROW nats_flow
#define STREAM_INGRESS nats_core_in
#define STREAM_PORT NATS_PORT
#include "scoped_stream.inc.c"

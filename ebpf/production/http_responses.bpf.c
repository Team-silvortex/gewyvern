#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

/* Only parse from established boundaries. Never look for status lines in a body. */
enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { STATUS, TEXT, LINE_LF, FIELD, NAME, LENGTH_START, LENGTH_DIGITS,
       LENGTH_END, FINAL_LF, BODY };
enum { CL=1, TE=2 };
#define MAX_BODY (16U * 1024 * 1024)
struct http_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault, count, closed, segments, max_batch;
    __u32 state, pos, status, candidates, has_length, left, header_bytes, reserved, statuses[32];
};
_Static_assert(sizeof(struct http_flow)==208, "HTTP response map ABI");
struct cursor { struct __sk_buff *skb; struct http_flow *r; __u32 at, end; };

static __always_inline int field_char(__u8 ch) {
    if ((ch>='a' && ch<='z') || (ch>='A' && ch<='Z') || (ch>='0' && ch<='9')) return 1;
    switch (ch) {
    case '!': case '#': case '$': case '%': case '&': case '\'': case '*':
    case '+': case '-': case '.': case '^': case '_': case '`': case '|': case '~':
        return 1;
    }
    return 0;
}

static long step(__u32 index, void *data) {
    struct cursor *c=data;
    struct http_flow *r=c->r;
    if (c->at>=c->end || r->fault) return 1;
    if (r->count>=32) goto limit;
    if (r->state==BODY) {
        __u32 n=c->end-c->at;
        if (n>r->left) n=r->left;
        c->at+=n;
        r->left-=n;
        if (!r->left) goto complete;
        return 0;
    }
    if (++r->header_bytes>8192) goto limit;
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb,c->at,&ch,1)) { r->fault=READ_FAILURE; return 1; }
    c->at++;
    __u32 space=ch==' ' || ch=='\t';
    switch (r->state) {
    case STATUS: {
        __u32 p=r->pos++;
        if (p<9) {
            if (ch!="HTTP/1.1 "[p]) goto malformed;
        } else if (p<12) {
            if (ch<'0' || ch>'9' || (p==9 && (ch<'1' || ch>'5'))) goto malformed;
            r->status=r->status*10+ch-'0';
        } else {
            if (ch!=' ') goto malformed;
            if (r->status==101) goto unsupported;
            r->state=TEXT;
        }
        break;
    }
    case TEXT:
        if (ch=='\r') r->state=LINE_LF;
        else if ((ch<32 && ch!='\t') || ch==127) goto malformed;
        break;
    case LINE_LF:
        if (ch!='\n') goto malformed;
        r->state=FIELD;
        break;
    case FIELD:
        if (ch=='\r') { r->state=FINAL_LF; break; }
        r->pos=0; r->candidates=CL|TE; r->state=NAME;
        /* fall through */
    case NAME: {
        __u32 p=r->pos;
        if (ch==':') {
            if (!p) goto malformed;
            if ((r->candidates&TE) && p==17) goto unsupported;
            if ((r->candidates&CL) && p==14) {
                if (r->has_length || r->status<200 || r->status==204) goto malformed;
                r->has_length=1; r->state=LENGTH_START;
            } else r->state=TEXT;
            break;
        }
        if (!field_char(ch)) goto malformed;
        /* Keep only candidate bits and position, never field name/value bytes. */
        if (p>=14 || (ch|32)!="content-length"[p]) r->candidates&=~CL;
        if (p>=17 || (ch|32)!="transfer-encoding"[p]) r->candidates&=~TE;
        r->pos=p+1;
        break;
    }
    case LENGTH_START:
        if (space) break;
        if (ch<'0' || ch>'9') goto malformed;
        r->state=LENGTH_DIGITS;
        /* fall through */
    case LENGTH_DIGITS:
        if (ch>='0' && ch<='9') {
            r->left=r->left*10+ch-'0';
            if (r->left>MAX_BODY) goto limit;
            break;
        }
        r->state=LENGTH_END;
        /* fall through */
    case LENGTH_END:
        if (space) break;
        if (ch!='\r') goto malformed;
        r->state=LINE_LF;
        break;
    case FINAL_LF:
        if (ch!='\n') goto malformed;
        /* A 304 length describes the selected representation, not a wire body. */
        if (r->status<200 || r->status==204 || r->status==304) goto complete;
        if (!r->has_length) goto unsupported;
        if (!r->left) goto complete;
        r->state=BODY;
        break;
    default: goto malformed;
    }
    return 0;
complete: {
    __u32 i=r->count;
    if (i>=32) goto limit;
    r->statuses[i]=r->status;
    r->count=i+1;
    r->state=STATUS;
    r->pos=r->status=r->has_length=r->left=r->header_bytes=0;
    return 0;
}
limit: r->fault=LIMIT; return 1;
unsupported: r->fault=UNSUPPORTED; return 1;
malformed: r->fault=MALFORMED; return 1;
}
#define STREAM_ROW http_flow
#define STREAM_INGRESS http_seq_in
#define STREAM_PORT HTTP_PORT
#include "scoped_stream.inc.c"

#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { DATA=1, NOOP=2, RSET=4, QUIT=8, MAIL=16, RCPT=32, HELO=64, EHLO=128, DOT=256 };
struct smtp_line { __u32 end, ack, kind; };
struct smtp_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault, count, closed, segments, max_batch;
    __u32 len, cr, mask, dot, code, more, multi, ack;
    struct smtp_line items[20];
};
_Static_assert(sizeof(struct smtp_flow)==320, "SMTP map ABI");
struct cursor { struct __sk_buff *skb; struct smtp_flow *r; __u32 at,end,outbound,segment_start,ack; };

/* Reduce verb prefixes to an allowlist bitset; never store arbitrary wire bytes. */
#define LETTERS(a,b,c,d) ((__u32)(a)|((__u32)(b)<<8)|((__u32)(c)<<16)|((__u32)(d)<<24))
#define MATCH(word,bit) ((((word)>>shift)&255)==upper ? bit : 0)
static __always_inline __u32 verbs(__u32 pos,__u8 ch) {
    __u32 shift=(pos&3)*8, upper=(ch>='a' && ch<='z') ? ch-32 : ch;
    return MATCH(LETTERS('D','A','T','A'),DATA)|MATCH(LETTERS('N','O','O','P'),NOOP)|
           MATCH(LETTERS('R','S','E','T'),RSET)|MATCH(LETTERS('Q','U','I','T'),QUIT)|
           MATCH(LETTERS('M','A','I','L'),MAIL)|MATCH(LETTERS('R','C','P','T'),RCPT)|
           MATCH(LETTERS('H','E','L','O'),HELO)|MATCH(LETTERS('E','H','L','O'),EHLO);
}
static long step(__u32 index,void *data) {
    struct cursor *c=data; struct smtp_flow *r=c->r;
    if (c->at>=c->end || r->fault) return 1;
    __u8 ch;
    if (bpf_skb_load_bytes(c->skb,c->at,&ch,1)) { r->fault=READ_FAILURE; return 1; }
    c->at++;
    __u32 n=r->len;
    if (!n && !r->cr) {
        if (!r->multi) r->ack=c->ack;
        r->code=r->more=r->dot=0; r->mask=255;
    }
    if (!r->cr && ch!='\r') {
        if (ch=='\n') goto malformed;
        if (n>=998) { r->fault=LIMIT; return 1; }
        if (c->outbound) {
            if (!n) r->dot=ch=='.';
            if (n<4) r->mask&=verbs(n,ch);
            else if (n==4) r->mask &= ch==' ' ? (MAIL|RCPT|EHLO|HELO|NOOP) : 0;
        } else if (n<3) {
            if (ch<'0'||ch>'9') goto malformed;
            r->code=r->code*10+ch-'0';
        } else if (n==3) {
            if (ch!='-' && ch!=' ') goto malformed;
            r->more=ch=='-';
        }
        r->len=n+1; return 0;
    }
    if (!r->cr) { r->cr=1; return 0; }
    if (ch!='\n') goto malformed;
    r->len=r->cr=0;
    __u32 kind;
    if (c->outbound) kind=n==1 && r->dot ? DOT : n>=4 ? r->mask : 0;
    else {
        if (n<3 || r->code<200 || r->code>=600 || (r->multi && r->code!=(r->multi&1023))) goto malformed;
        if (r->more) {
            __u32 lines=(r->multi>>10)+1;
            if (lines>=16) { r->fault=LIMIT; return 1; }
            r->multi=(lines<<10)|r->code; return 0;
        }
        r->multi=0; kind=r->code;
    }
    __u32 i=r->count;
    if (i>=20) { r->fault=LIMIT; return 1; }
    r->items[i]=(struct smtp_line){.end=r->next+(c->at-c->segment_start),.ack=r->ack,.kind=kind};
    r->count=i+1; return 0;
malformed: r->fault=MALFORMED; return 1;
}
#define STREAM_ROW smtp_flow
#define STREAM_INGRESS smtp_in
#define STREAM_EGRESS smtp_out
#define STREAM_PORT SMTP_PORT
#define STREAM_CURSOR_ACK
#define STREAM_INSERT_ATTR __noinline
#include "scoped_stream.inc.c"

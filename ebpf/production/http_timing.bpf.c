#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

#define HTTP_TIMING
#define HTTP_CAP 8
/* A pipeline can coalesce several request lines and header sets in one skb. */
#define STREAM_STEP_LIMIT 2048
#define STREAM_INGRESS http_timed_in
#define STREAM_EGRESS http_timed_out
#define STREAM_CURSOR_ACK
/* A timing row plus the packet parser exceeds the BPF stack. */
#define STREAM_ANCHOR_SCRATCH

/* One bit per method, shared with the Rust timing reader. Include the
 * delimiter in each match so neither a prefix nor a suffix can commit. */
enum { GET=1, HEAD=2, POST=4, PUT=8, PATCH=16, DELETE=32, OPTIONS=64 };
static __always_inline __u32 method_bits(__u32 p, __u8 ch) {
#define MATCH(m) (p<sizeof(#m) && ch==(#m " ")[p] ? (m) : 0)
    return MATCH(GET) | MATCH(HEAD) | MATCH(POST) | MATCH(PUT) |
           MATCH(PATCH) | MATCH(DELETE) | MATCH(OPTIONS);
#undef MATCH
}

#include "http_responses.bpf.c"

/* Look up only completed requests. The first segment of a final response
 * must already acknowledge its FIFO request, even if the header spans skbs. */
static __always_inline __u32 acknowledged_method(struct cursor *c) {
    struct http_flow *s=c->r;
    __u64 cookie=bpf_get_socket_cookie(c->skb);
    struct http_flow *q=bpf_map_lookup_elem(&client_flows,&cookie);
    if (!q || q->port!=s->port || q->raced || q->fault==SEQUENCE) return 0;
    __u32 i=s->finals, j=s->count;
    if (i>=HTTP_CAP || i>=q->count || j>=HTTP_CAP) return 0;
    i=HTTP_SLOT(q,i);
    j=HTTP_SLOT(s,j);
    __u32 base=HTTP_BASE(q), ack=s->edges[j]-base;
    if (ack<q->edges[i]-base || ack>q->next-base+1) return 0;
    return q->statuses[i];
}

#ifdef HTTP_ROLLING
/* 64 ns units, four bins per doubling after the first eight bins.
 * The last bin is open-ended. Keep the earliest exact maximum on ties.
 * Use global linkage so the verifier checks the bin search once, not
 * separately on every path through the seven metric updates. */
__noinline int account(struct http_distribution *d, __u64 ns,
                       __u32 index, __u32 method, __u32 status) {
    if (!d) return 0;
    __u64 v=ns>>6;
    __u32 shift=0;
#define REDUCE(k) if (v >= (4ULL << (k))) { v >>= (k); shift += (k); }
    REDUCE(16)
    REDUCE(8)
    REDUCE(4)
    REDUCE(2)
    REDUCE(1)
#undef REDUCE
    __u64 bin=4*shift+v;
    if (bin>127) bin=127;
    d->bins[bin]++;
    if (!d->method || ns>d->maximum) {
        d->maximum=ns;
        d->index=index;
        d->method=method;
        d->status=status;
    }
    return 1;
}

static __noinline int account_pair(struct http_flow *q, struct http_flow *s, __u32 i, __u32 j) {
    if (i>=HTTP_CAP || j>=HTTP_CAP) return 0;
    __u32 method=q->statuses[i], status=s->statuses[j], index=q->retired;
    if (!method || method>OPTIONS || (method & (method-1)) || status<200 || status>599) return 0;
    /* Clang lowers the remainder to multiply/subtract. Keep the index
     * bound explicit for the verifier before changing any histogram. */
    __u32 suffix=status%100;
    barrier_var(suffix);
    if (suffix>=100) return 0;
    __u64 a=q->first_ns[i], b=q->headers_ns[i], c=q->end_ns[i];
    __u64 d=s->first_ns[j], e=s->headers_ns[j], f=s->end_ns[j];
    if (!a || a>b || b>c || c>d || d>e || e>f) return 0;
    /* Match the one-hot method bits without a per-method branch chain. */
    __u32 m=!!(method & (HEAD|PUT|DELETE)) +
            2*!!(method & (POST|PUT|OPTIONS)) +
            4*!!(method & (PATCH|DELETE|OPTIONS));
    if (m>=7) return 0;
#ifdef HTTP_PROFILE
    __u64 start=PROFILE_NOW();
#endif
    account(&q->history[m],f-a,index,method,status);
    account(&s->history[0],b-a,index,method,status);
    account(&s->history[1],c-b,index,method,status);
    account(&s->history[2],d-c,index,method,status);
    account(&s->history[3],e-d,index,method,status);
    account(&s->history[4],f-e,index,method,status);
    if (index && a>=s->previous_end_ns)
        account(&s->history[5],a-s->previous_end_ns,index,method,status);
    account(&s->history[6],f-a,index,method,status);
    struct http_flow *side=status<400 ? q : s;
    struct http_status_class *group=&side->classes[(status/100)&1];
    group->counts[suffix]++;
    account(&group->total,f-a,index,method,status);
#ifdef HTTP_PROFILE
    /* Both directions are held. Keep the nested time once per pair,
     * regardless of which direction triggered retirement. */
    q->profile.account_ns+=PROFILE_NOW()-start;
    q->profile.accounts++;
#endif
    return 1;
}

/* Both directions are held. A final response owns every preceding interim
 * frame. Check their ACKs before discarding the only evidence of the pair.
 * Neither a staged EOF nor an in-flight upload can advance the window.
 * Verify this once, not on every parser path in both directions. */
__noinline int retire_oldest(struct http_flow *q, struct http_flow *s) {
    if (!q || !s || !q->count || !s->finals || q->port!=s->port ||
        q->fault || s->fault || q->raced || s->raced ||
        q->retired==0xffffffffU || s->retired>0xffffffffU-HTTP_CAP) return 0;
    __u32 i=HTTP_SLOT(q,0), base=HTTP_BASE(q);
    __u32 header=q->headers[i]-base, edge=q->edges[i]-base;
    if (!header || header>edge || edge>q->next-base) return 0;
    for (__u32 n=0; n<HTTP_CAP; n++) {
        if (n>=s->count) return 0;
        __u32 j=HTTP_SLOT(s,n), ack=s->edges[j]-base;
        if (ack<header || ack>q->next-base+1) return 0;
        if (s->statuses[j]<200) continue;
        if (ack<edge || !account_pair(q,s,i,j)) return 0;
        q->boundary=q->edges[i];
        q->retired++;
        q->count--;
        s->boundary=q->retired;
        s->previous_end_ns=s->end_ns[j];
        s->retired+=n+1;
        s->count-=n+1;
        s->finals--;
        return 1;
    }
    return 0;
}

/* stream_packets already owns this direction. Never wait on the other
 * direction or release a slot while the peer parser is using it. */
static __noinline int release_transaction(struct cursor *c) {
    __u64 cookie=bpf_get_socket_cookie(c->skb);
    struct http_flow *peer=bpf_map_lookup_elem(c->outbound ? (void *)&flows :
                                               (void *)&client_flows, &cookie);
    if (!peer) return 0;
    if (__sync_val_compare_and_swap(&peer->busy,0,1)) {
        __sync_fetch_and_or(&c->r->raced,1);
        return 0;
    }
    int ok=c->outbound ? retire_oldest(c->r,peer) : retire_oldest(peer,c->r);
    __sync_fetch_and_and(&peer->busy,0);
    return ok;
}
#endif

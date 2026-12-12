#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

#define HTTP_TIMING
/* Anchor creation and its caller share a 512-byte BPF stack budget. */
#define HTTP_CAP 8
/* A pipeline can coalesce several request lines and header sets in one skb. */
#define STREAM_STEP_LIMIT 2048
#define STREAM_INGRESS http_timed_in
#define STREAM_EGRESS http_timed_out
#define STREAM_CURSOR_ACK
#define STREAM_INSERT_ATTR __noinline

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
    __u32 ack=s->edges[j]-q->origin;
    if (ack<q->edges[i]-q->origin || ack>q->next-q->origin+1) return 0;
    return q->statuses[i];
}

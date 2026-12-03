#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

/* Prior-knowledge h2c. Never load field blocks or DATA. */
enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE };
enum { BLOCK_OPEN, BLOCK_END_STREAM, BLOCK_PROMISE };
struct h2_item { __u32 stream, detail; };
struct h2_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault;
    __u32 length, stream, last, error;
    __u16 left;
    __u8 pos, block_result;
    __u8 type, flags, preface, magic;
    /* Bounded by 24 event slots, 16 SETTINGS rounds, and three change states. */
    __u8 count, settings_frames, settings_acks, frame_change;
    __u32 segments;
    __u16 closed, max_batch;
    __u32 block_stream, continued, padded_headers, padded_data, priority_headers;
    __u32 promised, padded_promises;
    __u32 settings_changes;
    /* Separate tags avoid padding each event; the SYN anchor is stack-initialized. */
    __u8 tags[24];
    struct h2_item items[24];
    __u32 data_frames;
    __u64 window_octets[2];
    __u32 window_frames[2];
    __u64 data_flow_octets, data_padding_overhead;
};
_Static_assert(sizeof(struct h2_flow)==360, "HTTP/2 map ABI");
_Static_assert(__builtin_offsetof(struct h2_flow,data_frames)==316, "HTTP/2 DATA counter offset");
struct cursor { struct __sk_buff *skb; struct h2_flow *r; __u32 at, end, outbound; };

#ifdef H2_PUSH_SETTINGS
#define OBSERVED_SETTING 2
#elif defined(H2_STREAM_FLOW)
#define OBSERVED_SETTING 4
#endif

static __always_inline void record(struct h2_flow *r, __u8 tag, __u32 stream, __u32 detail) {
    __u32 i=r->count;
    if (i>=24) { r->fault=LIMIT; return; }
    r->tags[i]=tag;
    r->items[i]=(struct h2_item){stream, detail};
    r->count=i+1;
}

static __always_inline __u32 priority_bytes(__u32 type, __u32 flags) {
    return type==1 && (flags&32) ? 5 : 0;
}

static __always_inline __u32 prefix_bytes(__u32 type, __u32 flags) {
    return type==5 ? 4 : priority_bytes(type,flags);
}

static __always_inline void start_frame(struct h2_flow *r, __u32 outbound) {
    __u32 t=r->type, n=r->length, s=r->stream, f=r->flags;
    if (!r->preface && (t!=4 || (f&1))) r->fault=UNSUPPORTED;
    else if (r->block_stream ? (t!=9 || s!=r->block_stream) : t==9) r->fault=MALFORMED;
    else if (n>16384) r->fault=LIMIT;
    else if (((t<=3 || t==9) && !s) ||
             (t==5 && (outbound || !(s&1))) ||
             ((t<=1 || t==5) && n<prefix_bytes(t,f)+((f&8)!=0)) ||
             (t==2 && n!=5) || (t==3 && n!=4) ||
             (t==4 && (s || n%6 || ((f&1) && n))) ||
             (t==6 && (s || n!=8)) || (t==7 && (s || n<8)) ||
             (t==8 && n!=4)) r->fault=MALFORMED;
    r->left=n;
    r->last=r->error=0;
#ifdef H2_PUSH_SETTINGS
    r->frame_change=0;
#endif
}

static __always_inline void finish(struct h2_flow *r, __u32 outbound) {
    __u32 t=r->type, ends=r->flags&1;
    if (t==0) {
        if (r->data_frames==0xffffffffU) { r->fault=LIMIT; return; }
        r->data_frames++;
        r->data_flow_octets+=r->length;
        r->data_padding_overhead+=r->last;
    }
    if (t==8) {
        __u32 delta=r->error&0x7fffffff, scope=r->stream!=0;
        if (!delta) { r->fault=MALFORMED; return; }
        if (r->window_frames[scope]==0xffffffffU) { r->fault=LIMIT; return; }
        r->window_frames[scope]++;
        r->window_octets[scope]+=delta;
    }
    if (t==5) {
        __u32 id=r->last&0x7fffffff;
        if ((id&1) || id<=r->promised) { r->fault=MALFORMED; return; }
        r->promised=id;
    }
    if (priority_bytes(t,r->flags) && r->priority_headers!=0xffffffffU) r->priority_headers++;
    if (r->flags&8) {
        if (t==0 && r->padded_data!=0xffffffffU) r->padded_data++;
        if (t==1 && r->padded_headers!=0xffffffffU) r->padded_headers++;
        if (t==5 && r->padded_promises!=0xffffffffU) r->padded_promises++;
    }
    if (t==4) {
#ifdef H2_PUSH_SETTINGS
        if (outbound && !ends) {
            __u32 round=r->settings_frames;
            if (round>=16) { r->fault=LIMIT; return; }
            r->settings_changes |= (__u32)r->frame_change << (round*2);
            r->settings_frames=round+1;
        } else if (!outbound && ends) {
            if (r->settings_acks>=16) { r->fault=LIMIT; return; }
            r->settings_acks++;
        }
#endif
        r->preface=1;
    }
    if ((t==1 || t==5) && !(r->flags&4)) {
        r->block_stream=r->stream;
        r->block_result=t==5 ? BLOCK_PROMISE : ends;
        r->pos=0;
        return;
    } else if (t==9 && (r->flags&4)) {
        /* END_STREAM belongs to the opening HEADERS, never to CONTINUATION. */
        t=r->block_result==BLOCK_PROMISE ? 5 : 1;
        ends=r->block_result==BLOCK_END_STREAM;
        r->block_stream=r->block_result=0;
        if (r->continued!=0xffffffffU) r->continued++;
    }
    int retain=t==3 || (!outbound && ((t<2 && ends) || t==5 || t==7));
#ifdef H2_STREAM_FLOW
    retain |= t==0 || t==8;
#endif
    if (retain) {
        __u8 tag=t;
        __u32 detail=t==5 ? r->promised : r->error;
#ifdef H2_PUSH_SETTINGS
        /* No SETTINGS ACK can interleave a promise's continuation frames. */
        if (t==5) tag |= r->settings_acks << 3;
#endif
#ifdef H2_STREAM_FLOW
        if (t==0) {
            /* One slot even for END_STREAM. Only frame length and padding cost. */
            tag=16+ends;
            detail=(r->last<<16)|r->length;
        } else if (t==8) {
            tag=18;
            detail=r->error&0x7fffffff;
        }
#endif
        record(r,tag,t==7 ? r->last&0x7fffffff : r->stream,detail);
    }
    r->pos=0;
}

static long step(__u32 index, void *data) {
    struct cursor *c=data; struct h2_flow *r=c->r;
    if (c->at>=c->end || r->fault) return 1;
    if (c->outbound && r->magic<24) {
        static const char preamble[]="PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
        __u32 i=r->magic;
        __u8 ch;
        if (i>=sizeof(preamble)-1 || bpf_skb_load_bytes(c->skb,c->at,&ch,1)) r->fault=READ_FAILURE;
        else if (ch!=preamble[i]) r->fault=UNSUPPORTED;
        else { c->at++; r->magic=i+1; }
        return r->fault!=0;
    }
    __u32 pos=r->pos, off=r->length-r->left;
    __u32 pad=(r->flags&8)!=0;
    int pad_length=pos==9 && (r->type<=1 || r->type==5) && pad && !off;
    int promise_id=pos==9 && r->type==5 && off>=pad && off<pad+4;
    int setting_byte=0;
#ifdef OBSERVED_SETTING
    int settings=pos==9 && r->type==4;
    __u32 digit=off%6;
    setting_byte=settings && (digit<2 || r->last==OBSERVED_SETTING);
#endif
    if (pos==9 && !setting_byte && !pad_length && !promise_id && !(r->type==3 || r->type==8 || (!c->outbound && r->type==7 && off<8))) {
        __u32 n=c->end-c->at;
        if (n>r->left) n=r->left;
#ifdef OBSERVED_SETTING
        if (settings && n>6-digit) n=6-digit;
#endif
        c->at+=n; r->left-=n;
    } else {
        __u8 ch;
        if (bpf_skb_load_bytes(c->skb,c->at,&ch,1)) { r->fault=READ_FAILURE; return 1; }
        c->at++;
        if (pos<9) {
            if (!pos) r->length=ch;
            else if (pos<=2) r->length=(r->length<<8)|ch;
            else if (pos==3) r->type=ch;
            else if (pos==4) r->flags=ch;
            else if (pos==5) r->stream=ch&127;
            else r->stream=(r->stream<<8)|ch;
            r->pos=pos+1;
            if (pos<8) return 0;
            start_frame(r,c->outbound);
            if (r->fault) return 1;
        } else {
#ifdef OBSERVED_SETTING
            if (setting_byte) {
                if (!digit) { r->last=ch; r->error=0; }
                else if (digit==1) r->last=(r->last<<8)|ch;
                else {
                    r->error=(r->error<<8)|ch;
                    if (digit==5) {
#ifdef H2_STREAM_FLOW
                        if (r->error>0x7fffffff) { r->fault=MALFORMED; return 1; }
                        record(r,19,0,r->error);
                        if (r->fault) return 1;
#else
                        if (r->error>1 || (!c->outbound && r->error)) {
                            r->fault=MALFORMED; return 1;
                        }
                        r->frame_change=1+r->error;
#endif
                    }
                }
            } else
#endif
            if (pad_length) {
                /* Padding cannot overlap any fixed fields. */
                if (1U+ch+prefix_bytes(r->type,r->flags)>r->length) {
                    r->fault=MALFORMED; return 1;
                }
                if (r->type==0) r->last=1U+ch;
            } else if (promise_id || (r->type==7 && off<4)) r->last=(r->last<<8)|ch;
            else r->error=(r->error<<8)|ch;
            r->left--;
        }
    }
    if (!r->left) finish(r,c->outbound);
    return 0;
}
#define STREAM_ROW h2_flow
/* Once SEQUENCE is latched the frame scratch is dead and no events are exported. */
#define STREAM_SEQUENCE_CONTEXT(row, delta, len, flags) do { \
    (row)->last = (delta); \
    (row)->error = (len) | ((flags) << 16) | ((__u32)(row)->closed << 24); \
} while (0)
/* Do not keep the SYN's large initial row on the stack during bpf_loop callbacks. */
#define STREAM_INSERT_ATTR __noinline
#define STREAM_INGRESS h2_frames_in
#define STREAM_PORT HTTP2_PORT
#ifdef H2_CLIENT_RESETS
#define STREAM_EGRESS h2_resets_out
#endif
#include "scoped_stream.inc.c"

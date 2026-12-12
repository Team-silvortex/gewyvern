#include <linux/bpf.h>
#include <bpf/bpf_helpers.h>

/* Only parse from established boundaries. Never look for status lines in a body. */
enum { SEQUENCE=1, MALFORMED, UNSUPPORTED, LIMIT, BUDGET, READ_FAILURE, UNMATCHED };
enum { STATUS, TEXT, LINE_LF, FIELD, NAME, LENGTH_START, LENGTH_DIGITS,
       VALUE_END, CODING, FINAL_LF, BODY, CHUNK_SIZE, SIZE_LF, DATA_CR, DATA_LF,
       EXT_START, EXT_NAME, EXT_EQUALS, EXT_VALUE, EXT_TOKEN, EXT_QUOTED,
       EXT_ESCAPE, EXT_END, EXT_SEMICOLON, TARGET, VERSION, STAR_END };
enum { CL=1, TE=2, TRAILERS=3, UNTIL_FIN=4 };
/* State ranges consumed by Flow::body_progress in the Rust map reader. */
_Static_assert(BODY==10 && CHUNK_SIZE==11 && SIZE_LF==12 && DATA_CR==13 && DATA_LF==14 &&
               EXT_START==15 && EXT_SEMICOLON==23, "HTTP body progress ABI");
#define MAX_BODY (16U * 1024 * 1024)
#define MAX_METADATA 8192U
#ifndef HTTP_TIMING
#define HTTP_CAP 32
#endif
#ifdef HTTP_ROLLING
/* At most one observation per retired transaction per distribution.
 * The retirement counter stops before a u32 bin can overflow. */
struct http_distribution {
    __u32 bins[128], index;
    __u16 method, status;
    __u64 maximum;
};
struct http_status_class {
    struct http_distribution total;
    __u32 counts[100];
};
#ifdef HTTP_PROFILE
/* Only the ignored Linux test worker defines HTTP_PROFILE. Counts and
 * timings use the same layout, but the counts build adds no clock reads. */
struct http_profile {
    __u64 loop_ns, callbacks, read_ns, refills;
    __u64 release_ns, releases, account_ns, accounts;
};
#define PROFILE_NOW() (HTTP_PROFILE==2 ? bpf_ktime_get_ns() : 0ULL)
#endif
#endif
struct http_flow {
    __u64 busy, raced;
    __u32 origin, next, port, fault, count, closed, segments, max_batch;
    __u32 state, pos, status, candidates, framing, left, metadata_bytes, decoded, statuses[HTTP_CAP];
#ifdef HTTP_TIMING
    __u64 first_ns[HTTP_CAP], headers_ns[HTTP_CAP], end_ns[HTTP_CAP];
    __u32 edges[HTTP_CAP], headers[HTTP_CAP], finals, rejected_meta;
    __u64 last_payload_ns;
    __u32 last_segment_len, repeated_request_segments;
#ifdef HTTP_ROLLING
    __u32 retired, boundary;
    __u64 previous_end_ns;
    /* Requests: total by method. Responses: phases, idle and total. */
    struct http_distribution history[7];
    /* Split final status storage across the two equal-sized maps:
     * 2xx/3xx on the request side, 4xx/5xx on the response side. */
    struct http_status_class classes[2];
#ifdef HTTP_PROFILE
    struct http_profile profile;
#endif
#endif
#endif
};
#ifdef HTTP_ROLLING
_Static_assert(sizeof(struct http_distribution)==528 && sizeof(struct http_status_class)==928 &&
               HTTP_CAP==8, "rolling HTTP map ABI");
#ifdef HTTP_PROFILE
_Static_assert(sizeof(struct http_flow)==6024, "profiled rolling HTTP map ABI");
#else
_Static_assert(sizeof(struct http_flow)==5960, "rolling HTTP map ABI");
#endif
#define STREAM_REPLY_COUNT(r) ((r)->retired + (r)->count)
#define HTTP_SLOT(r,i) (((r)->retired+(i)) & (HTTP_CAP-1))
#define HTTP_BASE(q) ((q)->retired ? (q)->boundary : (q)->origin)
#else
#define HTTP_SLOT(r,i) (i)
#define HTTP_BASE(q) ((q)->origin)
#ifdef HTTP_TIMING
_Static_assert(sizeof(struct http_flow)==392, "HTTP timing map ABI");
#endif
#endif
#ifdef HTTP_TIMING
/* Only the same local TCP sender can qualify. Its previous segment must
 * end exactly one request and still be fully outstanding. Never infer
 * equality of payload contents or re-parse a repeated sequence range. */
static __always_inline int http_request_repeat(struct __sk_buff *ctx, struct http_flow *r,
                                              __u32 seq, __u32 len, __u32 flags) {
    int plain = flags == 0x10 || flags == 0x18;
    if (seq == r->next) {
        r->last_segment_len = plain ? len : 0;
        return 0;
    }
    __u32 n = r->count;
    if (!plain || len != r->last_segment_len || seq + len != r->next ||
        !n || n > HTTP_CAP || r->edges[HTTP_SLOT(r,n-1)] != r->next) return 0;
    if (n > 1 && r->next - r->edges[HTTP_SLOT(r,n-2)] < len) return 0;
#ifdef HTTP_ROLLING
    if (n==1 && r->retired && r->next-r->boundary < len) return 0;
#endif
    struct bpf_sock *sk = ctx->sk;
    if (!sk) return 0;
    struct bpf_tcp_sock *tcp = bpf_tcp_sock(sk);
    if (!tcp || tcp->snd_nxt != r->next || (__s32)(seq - tcp->snd_una) < 0) return 0;
    if (r->repeated_request_segments != 0xffffffffU) r->repeated_request_segments++;
    return 1;
}
#define STREAM_REPEATED_PAYLOAD http_request_repeat
/* A sequence fault is terminal, so the parser's candidate mask is dead. */
#define STREAM_SEQUENCE_CONTEXT(row, delta, len, flags) do { \
    (row)->candidates = (delta); \
    (row)->rejected_meta = (len) | ((flags) << 16) | ((row)->closed << 24); \
} while (0)
#define STREAM_PAYLOAD_PROGRESS(r) ((r)->last_payload_ns=bpf_ktime_get_ns())
static __always_inline void http_fin(struct http_flow *r) {
    __u32 slot=r->count;
    if (slot<HTTP_CAP && r->framing==UNTIL_FIN)
        r->end_ns[HTTP_SLOT(r,slot)]=bpf_ktime_get_ns();
}
#define STREAM_ACCEPTED_FIN(r) http_fin(r)
struct http_window {
    __u32 base;
    __u8 bytes[32];
    __u32 extra_steps; /* Metadata consumed beyond one byte per callback. */
#ifdef HTTP_PROFILE
    __u64 read_ns, refills;
#endif
};

/* Global linkage lets the kernel verify the variable-length load once,
 * independently of framing and rolling history. No map holds these bytes. */
__noinline int http_refill(struct __sk_buff *skb, struct http_window *w,
                           __u32 at, __u32 end) {
    if (!w || at>=end) return 1;
    __u32 n=end-at;
    /* Keep the nonzero check on the helper argument, not end != at. */
    barrier_var(n);
    if (n>sizeof(w->bytes)) n=sizeof(w->bytes);
#ifdef HTTP_PROFILE
    __u64 start=PROFILE_NOW();
#endif
    if (!n || bpf_skb_load_bytes(skb,at,w->bytes,n)) return 1;
#ifdef HTTP_PROFILE
    w->read_ns+=PROFILE_NOW()-start;
    w->refills++;
#endif
    w->base=at;
    return 0;
}

struct cursor {
    struct __sk_buff *skb;
    struct http_flow *r;
    __u32 at,end,outbound,segment_start,ack;
    struct http_window window;
};
static __always_inline __u32 acknowledged_method(struct cursor *c);
#ifdef HTTP_ROLLING
static __noinline int release_transaction(struct cursor *c);
#endif
#else
_Static_assert(sizeof(struct http_flow)==208, "HTTP response map ABI");
struct cursor { struct __sk_buff *skb; struct http_flow *r; __u32 at, end; };
#endif

static __always_inline int field_char(__u8 ch) {
    if ((ch>='a' && ch<='z') || (ch>='A' && ch<='Z') || (ch>='0' && ch<='9')) return 1;
    switch (ch) {
    case '!': case '#': case '$': case '%': case '&': case '\'': case '*':
    case '+': case '-': case '.': case '^': case '_': case '`': case '|': case '~':
        return 1;
    }
    return 0;
}

static __always_inline int text_char(__u8 ch) {
    return ch=='\t' || (ch>=32 && ch!=127);
}

static __always_inline __u32 field_candidates(__u32 mask, __u32 p, __u8 ch) {
    if (p>=14 || (ch|32)!="content-length"[p]) mask&=~CL;
    if (p>=17 || (ch|32)!="transfer-encoding"[p]) mask&=~TE;
    return mask;
}

#ifdef HTTP_TIMING
static __always_inline int target_char(__u8 ch) {
    return ch>=33 && ch<=126 && ch!='#';
}

/* One monotonic scan per helper: do not carry multiple parser states
 * around a bounded loop. Only consume LF immediately after a valid CR. */
__noinline int http_text(struct http_window *w, struct http_flow *r,
                         __u32 offset, __u32 limit) {
    if (!w || !r) return 0;
    __u32 n=0;
    for (; n<sizeof(w->bytes); n++) {
        if (n>=limit) break;
        __u32 i=offset+n;
        barrier_var(i);
        if (i>=sizeof(w->bytes)) break;
        __u8 ch=w->bytes[i];
        if (ch=='\r') {
            r->state=LINE_LF;
            n++;
            if (n<limit && i+1<sizeof(w->bytes) && w->bytes[i+1]=='\n') {
                r->state=FIELD;
                n++;
            }
            break;
        }
        if (!text_char(ch)) break;
    }
    return n;
}

static __always_inline __u32 http_span_limit(struct http_flow *r, __u32 at,
                                             __u32 end, __u32 steps) {
    if (at>=end || steps>=STREAM_STEP_LIMIT || r->metadata_bytes>=MAX_METADATA) return 0;
    __u32 limit=end-at;
    if (limit>STREAM_STEP_LIMIT-steps) limit=STREAM_STEP_LIMIT-steps;
    if (limit>MAX_METADATA-r->metadata_bytes) limit=MAX_METADATA-r->metadata_bytes;
    return limit;
}

/* Commit only a complete common Content-Length value after the scalar
 * framing checks. On a split, overflow or unusual whitespace leave the
 * entire value to step(), including its first-error and budget ordering. */
__noinline int http_length_line(struct http_window *w, struct http_flow *r,
                                __u32 at, __u32 end, __u32 steps) {
    if (!w || !r) return 0;
    __u32 limit=http_span_limit(r,at,end,steps), offset=at-w->base;
    if (limit<3 || offset>sizeof(w->bytes)-3) return 0;
    __u8 first=w->bytes[offset];
    __u32 start=first==' ' || first=='\t', value=0;
    for (__u32 digits=0; digits<=8; digits++) {
        __u32 n=start+digits;
        if (n+1>=limit) break;
        __u32 i=offset+n;
        barrier_var(i);
        if (i>=sizeof(w->bytes)-1) break;
        __u8 ch=w->bytes[i];
        if (ch=='\r') {
            if (!digits || w->bytes[i+1]!='\n') break;
            r->left=value;
            r->state=FIELD;
            w->extra_steps+=n+2;
            r->metadata_bytes+=n+2;
            return n+2;
        }
        if (ch<'0' || ch>'9') break;
        value=value*10+ch-'0';
        if (value>MAX_BODY) break;
    }
    return 0;
}

/* The first byte has established the state. Within this read and both
 * budgets, finish at most one line. Leave framing decisions, the empty
 * line and invalid bytes for step(), including across short reads. */
__noinline int http_span(struct http_window *w, struct http_flow *r,
                         __u32 at, __u32 end, __u32 steps) {
    if (!w || !r) return 0;
    __u32 limit=http_span_limit(r,at,end,steps), offset=at-w->base;
    if (!limit || offset>=sizeof(w->bytes)) return 0;
    __u32 state=r->state, mask=r->candidates, n=0;
    if (state==TEXT) goto text;
    for (; n<sizeof(w->bytes); n++) {
        if (n>=limit) break;
        /* Keep the checked index intact across the BPF pointer addition. */
        __u32 i=offset+n;
        barrier_var(i);
        if (i>=sizeof(w->bytes)) break;
        __u8 ch=w->bytes[i];
        if (state==NAME) {
            /* After the first letter at most one candidate remains. A
             * mismatch or a framing colon belongs to the scalar parser. */
            if (mask) {
                /* Validate before ASCII folding: CR | 32 also equals '-'. */
                if (!field_char(ch) || !field_candidates(mask,r->pos+n,ch)) break;
            } else if (ch==':') {
                r->pos+=n;
                r->state=TEXT;
                n++;
                goto text;
            } else if (!field_char(ch)) {
                break;
            }
        } else if (state==TARGET) {
            if (!target_char(ch)) break;
        } else {
            /* Only entered after the initial H. The next delimiter
             * differs between a request version and a status line. */
            if (n>=7 || ch!="TTP/1.1"[n]) break;
        }
    }
    r->pos+=n;
    /* After H + TTP/1.1, consume " ddd " only as a complete unit.
     * Leave short reads, invalid separators/digits and upgrades to step(). */
    if (state==STATUS && n==7 && limit>=12 && offset<=sizeof(w->bytes)-12) {
        const __u8 *p=&w->bytes[offset+7];
        __u32 a=p[1]-'0', b=p[2]-'0', d=p[3]-'0';
        if (p[0]==' ' && p[4]==' ' && a>=1 && a<=5 && b<=9 && d<=9) {
            __u32 code=100*a+10*b+d;
            if (code!=101) {
                r->status=code;
                r->pos+=5;
                r->state=TEXT;
                n=12;
                goto text;
            }
        }
    }
    goto done;
text:
    if (n<limit && offset+n<sizeof(w->bytes))
        n+=http_text(w,r,offset+n,limit-n);
done:
    w->extra_steps+=n;
    r->metadata_bytes+=n;
    return n;
}
#endif

#ifdef HTTP_TIMING
/* Keep the cache branches out of the main state machine to limit
 * verifier work. Body steps can jump over a stack-only window; a short
 * final read is safe because step() always checks at < end. */
static __noinline int read_byte(struct cursor *c, __u8 *ch) {
    __u32 offset=c->at-c->window.base;
    if (!c->window.base || offset>=sizeof(c->window.bytes)) {
        if (http_refill(c->skb,&c->window,c->at,c->end)) return 1;
        offset=0;
    }
    *ch=c->window.bytes[offset];
    return 0;
}
#else
static __always_inline int read_byte(struct cursor *c, __u8 *ch) {
    return bpf_skb_load_bytes(c->skb,c->at,ch,1);
}
#endif

static long step(__u32 index, void *data) {
    struct cursor *c=data;
    struct http_flow *r=c->r;
    if (c->at>=c->end || r->fault) return 1;
#ifdef HTTP_TIMING
    /* The stream wrapper reports BUDGET if payload remains. Check before
     * retiring a transaction, just as if bpf_loop had run out of steps. */
    __u32 used=index+c->window.extra_steps;
    if (used>=STREAM_STEP_LIMIT) return 1;
#endif
#ifdef HTTP_ROLLING
    if (r->count==HTTP_CAP) {
#ifdef HTTP_PROFILE
        __u64 start=PROFILE_NOW();
#endif
        if (!release_transaction(c)) goto limit;
#ifdef HTTP_PROFILE
        r->profile.release_ns+=PROFILE_NOW()-start;
        r->profile.releases++;
#endif
    }
#endif
    if (r->count>=HTTP_CAP) goto limit;
    __u32 slot=HTTP_SLOT(r,r->count);
#ifdef HTTP_TIMING
    __u32 request=c->outbound;
#else
    const __u32 request=0;
#endif
    if (r->state==BODY) {
        __u32 n=c->end-c->at;
        if (r->framing==UNTIL_FIN) {
            if (n>MAX_BODY-r->decoded) goto limit;
            r->decoded+=n;
            c->at=c->end;
            return 0;
        }
        if (n>r->left) n=r->left;
        c->at+=n;
        r->left-=n;
        if (!r->left) {
            if (r->framing==CL) goto complete;
            r->state=DATA_CR;
        }
        return 0;
    }
    /* Include chunk lines, separators, and trailers in the per-response budget. */
    if (++r->metadata_bytes>MAX_METADATA) goto limit;
    __u8 ch;
    if (read_byte(c,&ch)) { r->fault=READ_FAILURE; return 1; }
    c->at++;
    __u32 space=ch==' ' || ch=='\t';
    switch (r->state) {
    case STATUS: {
        __u32 p=r->pos++;
#ifdef HTTP_TIMING
        if (!p) r->first_ns[slot]=bpf_ktime_get_ns();
        if (request) {
            __u32 bits=method_bits(p,ch);
            r->candidates=p ? r->candidates&bits : bits;
            if (!r->candidates) goto unsupported;
            if (ch==' ') {
                r->status=r->candidates;
                r->state=TARGET; r->pos=0;
            }
            break;
        }
        if (!p) r->edges[slot]=c->ack;
#endif
        if (p<9) {
            if (ch!="HTTP/1.1 "[p]) goto malformed;
#ifdef HTTP_TIMING
            if (!p) goto span;
#endif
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
#ifdef HTTP_TIMING
    case TARGET:
        if (!r->pos && r->status==OPTIONS && ch=='*') { r->state=STAR_END; break; }
        if (!r->pos && ch!='/') goto unsupported;
        if (ch==' ') { r->state=VERSION; r->pos=0; }
        else if (!target_char(ch)) goto malformed;
        else { r->pos++; goto span; }
        break;
    case STAR_END:
        if (ch!=' ') goto unsupported;
        r->state=VERSION; r->pos=0;
        break;
    case VERSION: {
        __u32 p=r->pos++;
        if (p>=9 || ch!="HTTP/1.1\r"[p]) goto malformed;
        if (!p) goto span;
        if (p==8) r->state=LINE_LF;
        break;
    }
#endif
    case TEXT:
        if (ch=='\r') r->state=LINE_LF;
        else if (!text_char(ch)) goto malformed;
#ifdef HTTP_TIMING
        else goto span;
#endif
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
            __u32 field = ((r->candidates&TE) && p==17) ? TE :
                          ((r->candidates&CL) && p==14) ? CL : 0;
            if (field) {
                if (r->framing==TRAILERS || r->framing==field ||
                    (!request && (r->status<200 || r->status==204))) goto malformed;
                if (r->framing) goto unsupported; /* CL and TE in either order */
                r->framing=field; r->pos=0;
                r->state=field==CL ? LENGTH_START : CODING;
#ifdef HTTP_TIMING
                if (field==CL)
                    c->at+=http_length_line(&c->window,r,c->at,c->end,used+1);
#endif
            } else r->state=TEXT;
            break;
        }
        if (!field_char(ch)) goto malformed;
        /* Keep only candidate bits and position, never field name/value bytes. */
        r->candidates=field_candidates(r->candidates,p,ch);
        r->pos=p+1;
#ifdef HTTP_TIMING
        goto span;
#endif
        break;
    }
    case CODING: {
        __u32 p=r->pos;
        if (!p && space) break;
        if (p>=7 || (ch|32)!="chunked"[p]) goto unsupported;
        if (++r->pos==7) r->state=VALUE_END;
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
        r->state=VALUE_END;
        /* fall through */
    case VALUE_END:
        if (space) break;
        if (r->framing==TE && ch!='\r') goto unsupported;
        if (ch!='\r') goto malformed;
        r->state=LINE_LF;
        break;
    case FINAL_LF:
        if (ch!='\n') goto malformed;
        if (r->framing==TRAILERS) goto complete;
#ifdef HTTP_TIMING
        r->headers_ns[slot]=bpf_ktime_get_ns();
        if (request) {
            r->headers[slot]=r->next+(c->at-c->segment_start);
            if (!r->framing) goto complete;
        } else if (r->status>=200) {
            /* HEAD advertises the representation length but sends no body. */
            __u32 method=acknowledged_method(c);
            if (!method) { r->fault=UNMATCHED; return 1; }
            if (method==HEAD) goto complete;
        }
#endif
        if (!request && (r->status<200 || r->status==204 || r->status==304)) goto complete;
        if (r->framing==TE) { r->state=CHUNK_SIZE; r->pos=0; break; }
        if (!r->framing) {
            /* Only responses reach this branch. Stage one last code without
             * advancing count: the reader requires an in-order server FIN. */
            r->framing=UNTIL_FIN;
            r->statuses[slot]=r->status;
            r->state=BODY;
            break;
        }
        if (!r->left) goto complete;
        /* Match chunked accounting: declared data so far minus left is observed. */
        r->decoded=r->left;
        r->state=BODY;
        break;
    case CHUNK_SIZE: {
        __u8 lower=ch|32;
        __u32 digit;
        if (ch>='0' && ch<='9') digit=ch-'0';
        else if (lower>='a' && lower<='f') digit=lower-'a'+10;
        else {
            if (!r->pos) goto malformed;
            goto after_extension;
        }
        /* The previous size is bounded by 16 MiB, so this cannot wrap u32. */
        r->left=r->left*16+digit;
        if (r->left>MAX_BODY-r->decoded) goto limit;
        r->pos++;
        break;
    }
    case EXT_START:
        if (space) break;
        if (!field_char(ch)) goto malformed;
        r->state=EXT_NAME; break;
    case EXT_NAME:
        if (field_char(ch)) break;
        if (space) { r->state=EXT_EQUALS; break; }
        if (ch!='=') goto after_extension;
        r->state=EXT_VALUE; break;
    case EXT_EQUALS:
        if (space) break;
        if (ch=='=') r->state=EXT_VALUE;
        else if (ch==';') r->state=EXT_START;
        else goto malformed;
        break;
    case EXT_VALUE:
        if (space) break;
        if (ch=='"') r->state=EXT_QUOTED;
        else if (field_char(ch)) r->state=EXT_TOKEN;
        else goto malformed;
        break;
    case EXT_QUOTED:
    case EXT_ESCAPE:
        if ((ch<32 && ch!='\t') || ch==127) goto malformed;
        if (r->state==EXT_ESCAPE) r->state=EXT_QUOTED;
        else if (ch=='\\') r->state=EXT_ESCAPE;
        else if (ch=='"') r->state=EXT_END;
        break;
    case EXT_TOKEN:
        if (field_char(ch)) break;
        /* fall through */
    case EXT_END:
after_extension:
        if (ch=='\r') { r->state=SIZE_LF; break; }
        if (space) { r->state=EXT_SEMICOLON; break; }
        /* fall through */
    case EXT_SEMICOLON:
        if (space) break;
        if (ch!=';') goto malformed;
        r->state=EXT_START; break;
    case SIZE_LF:
        if (ch!='\n') goto malformed;
        if (r->left) {
            r->decoded+=r->left;
            r->state=BODY;
        } else {
            /* Zero starts the trailer section. Only its empty line commits. */
            r->framing=TRAILERS;
            r->state=FIELD;
        }
        break;
    case DATA_CR:
        if (ch!='\r') goto malformed;
        r->state=DATA_LF; break;
    case DATA_LF:
        if (ch!='\n') goto malformed;
        r->pos=0; r->state=CHUNK_SIZE; break;
    default: goto malformed;
    }
    return 0;
#ifdef HTTP_TIMING
span:
    c->at+=http_span(&c->window,r,c->at,c->end,used+1);
    return 0;
#endif
complete: {
    __u32 count=r->count;
    if (count>=HTTP_CAP) goto limit;
    __u32 i=HTTP_SLOT(r,count);
#ifdef HTTP_TIMING
    /* A bodyless frame ends at the header boundary, not a second clock read. */
    r->end_ns[i]=(r->state==FINAL_LF && r->framing!=TRAILERS) ?
        r->headers_ns[i] : bpf_ktime_get_ns();
    if (request) {
        r->edges[i]=r->next+(c->at-c->segment_start);
    } else if (r->status>=200) r->finals++;
#endif
    r->statuses[i]=r->status;
    r->count=count+1;
    r->state=STATUS;
    r->pos=r->status=r->framing=r->left=r->metadata_bytes=r->decoded=0;
    return 0;
}
limit: r->fault=LIMIT; return 1;
unsupported: r->fault=UNSUPPORTED; return 1;
malformed: r->fault=MALFORMED; return 1;
}
#define STREAM_ROW http_flow
#ifdef HTTP_PROFILE
static __always_inline void profile_loop(struct cursor *c) {
    __u64 start=PROFILE_NOW();
    long calls=bpf_loop(STREAM_STEP_LIMIT, step, c, 0);
    __u64 end=PROFILE_NOW();
    struct http_profile *p=&c->r->profile;
    p->loop_ns+=end-start;
    p->callbacks+=calls;
    p->read_ns+=c->window.read_ns;
    p->refills+=c->window.refills;
}
#define STREAM_RUN_LOOP(c) profile_loop(c)
#endif
#ifndef HTTP_TIMING
#define STREAM_INGRESS http_seq_in
#endif
#define STREAM_PORT HTTP_PORT
#include "scoped_stream.inc.c"

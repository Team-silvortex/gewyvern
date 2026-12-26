/* Test only: run production step() on byte slices, not sockets or a kernel. */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef uint8_t __u8;
typedef uint32_t __u32;
typedef uint64_t __u64;
#ifndef __always_inline
#define __always_inline inline
#endif
struct __sk_buff { const char *data; __u32 len; };
static int bpf_skb_load_bytes(struct __sk_buff *s, __u32 at, void *out, __u32 n) {
    if (at > s->len || n > s->len - at) return -1;
    memcpy(out, s->data + at, n);
    return 0;
}

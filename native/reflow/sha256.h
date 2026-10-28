/* Self-contained SHA-256 (no dependencies).
 * Shared by the injector (target verification) and the build-time
 * oracle probe. Cross-checked against Get-FileHash at build time. */
#ifndef REFLOW_SHA256_H
#define REFLOW_SHA256_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t h[8];
    uint64_t len; /* total bits fed */
    unsigned char buf[64];
    size_t buflen;
} ReflowSha256;

void reflow_sha256_init(ReflowSha256 *c);
void reflow_sha256_update(ReflowSha256 *c, const void *data, size_t n);
void reflow_sha256_final(ReflowSha256 *c, unsigned char out[32]);

#endif

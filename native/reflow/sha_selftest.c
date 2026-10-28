/* Build-time SHA-256 oracle probe (not shipped).
 * Usage: sha_selftest.exe <file>  -> prints lowercase hex digest.
 * Exercises the shared sha256.c implementation so the build script can
 * cross-check it against PowerShell Get-FileHash (independent oracle).
 */
#include <stdio.h>
#include <windows.h>

#include "sha256.h"

int wmain(int argc, wchar_t **argv) {
    ReflowSha256 c;
    HANDLE f;
    unsigned char out[32];
    if (argc != 2)
        return 2;
    reflow_sha256_init(&c);
    f = CreateFileW(argv[1], GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return 1;
    for (;;) {
        unsigned char chunk[65536];
        DWORD got = 0;
        if (!ReadFile(f, chunk, sizeof(chunk), &got, NULL)) {
            CloseHandle(f);
            return 1;
        }
        if (got == 0)
            break;
        reflow_sha256_update(&c, chunk, got);
    }
    CloseHandle(f);
    reflow_sha256_final(&c, out);
    for (int i = 0; i < 32; i++)
        printf("%02x", out[i]);
    printf("\n");
    return 0;
}

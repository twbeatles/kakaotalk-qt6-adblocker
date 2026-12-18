/* Native reflow injector (replaces the Frida/Python helper EXE).
 *
 * External contract is identical to scripts/experimental/qt_reflow_probe.py:
 * same CLI, same state files/statuses, same fences, same artifacts. The Rust
 * launcher needs no changes. The Qt payload DLL is embedded as a Windows
 * resource (single-file deployment) and hash-pinned next to the EXE image.
 */
#include <windows.h>

#include <math.h>
#include <psapi.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#include "reflow_proto.h"
#include "sha256.h"
#include "validate.h"
#include "profile_pins.h"

/* Compile-time layout check (portable idiom; MSVC C accepts this). */
typedef char reflow_block_size_check[(sizeof(ReflowBlock) == 65640) ? 1 : -1];

static int sha256_file(const wchar_t *path, unsigned char out[32]) {
    ReflowSha256 c;
    HANDLE f;
    reflow_sha256_init(&c);
    f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    for (;;) {
        unsigned char chunk[65536];
        DWORD got = 0;
        if (!ReadFile(f, chunk, sizeof(chunk), &got, NULL)) {
            CloseHandle(f);
            return -1;
        }
        if (got == 0)
            break;
        reflow_sha256_update(&c, chunk, got);
    }
    CloseHandle(f);
    reflow_sha256_final(&c, out);
    return 0;
}

static void hex_of(const unsigned char in[32], char out[65]) {
    static const char *digits = "0123456789abcdef";
    for (int i = 0; i < 32; i++) {
        out[i * 2] = digits[in[i] >> 4];
        out[i * 2 + 1] = digits[in[i] & 15];
    }
    out[64] = 0;
}

/* ---------------- options ---------------- */
typedef struct {
    int pid; /* -1 = auto discover */
    uint64_t hwnd;
    int apply;
    int hold;
    int stop;
    int test_enforcement;
    int test_gates;
    int protocol_version;
    int parent_pid;
    /* Host-supplied image pins (64 hex each; empty = use build pins). The
     * host verified the publisher signature before computing them. */
    char pin_exe[65];
    char pin_qt[4][65];
    wchar_t control_dir[32768];
    char session_id[256];
} Options;

static int wstreq(const wchar_t *a, const wchar_t *b) {
    return wcscmp(a, b) == 0;
}

/* Copies one 64-hex-digit pin; rejects anything else. */
static int parse_pin(const wchar_t *src, size_t len, char out[65]) {
    if (len != 64)
        return -1;
    for (size_t i = 0; i < 64; i++) {
        wchar_t c = src[i];
        if (!((c >= L'0' && c <= L'9') || (c >= L'a' && c <= L'f') || (c >= L'A' && c <= L'F')))
            return -1;
        out[i] = (char)c;
    }
    out[64] = 0;
    return 0;
}

/* "core,gui,qml,quick" -> four pins. */
static int parse_qt_pins(const wchar_t *src, char out[4][65]) {
    const wchar_t *at = src;
    for (int i = 0; i < 4; i++) {
        const wchar_t *end = wcschr(at, L',');
        size_t len = end ? (size_t)(end - at) : wcslen(at);
        if ((i < 3) != (end != NULL) || parse_pin(at, len, out[i]) != 0)
            return -1;
        at = end ? end + 1 : at + len;
    }
    return 0;
}

static int parse_options(int argc, wchar_t **argv, Options *o) {
    memset(o, 0, sizeof(*o));
    o->pid = -1;
    for (int i = 1; i < argc; i++) {
        if (wstreq(argv[i], L"--pid") && i + 1 < argc) {
            o->pid = _wtoi(argv[++i]);
        } else if (wstreq(argv[i], L"--hwnd") && i + 1 < argc) {
            o->hwnd = (uint64_t)wcstoull(argv[++i], NULL, 0);
        } else if (wstreq(argv[i], L"--apply")) {
            o->apply = 1;
        } else if (wstreq(argv[i], L"--hold")) {
            o->hold = 1;
        } else if (wstreq(argv[i], L"--stop")) {
            o->stop = 1;
        } else if (wstreq(argv[i], L"--test-enforcement")) {
            o->test_enforcement = 1;
        } else if (wstreq(argv[i], L"--test-gates")) {
            o->test_gates = 1;
        } else if (wstreq(argv[i], L"--control-dir") && i + 1 < argc) {
            wcsncpy(o->control_dir, argv[++i], 32767);
            o->control_dir[32767] = 0;
        } else if (wstreq(argv[i], L"--session-id") && i + 1 < argc) {
            if (WideCharToMultiByte(CP_UTF8, 0, argv[++i], -1, o->session_id,
                                    (int)sizeof(o->session_id), NULL, NULL)
                == 0)
                return -1;
        } else if (wstreq(argv[i], L"--parent-pid") && i + 1 < argc) {
            o->parent_pid = _wtoi(argv[++i]);
        } else if (wstreq(argv[i], L"--protocol-version")) {
            o->protocol_version = 1;
        } else if (wstreq(argv[i], L"--pin-exe") && i + 1 < argc) {
            ++i;
            if (parse_pin(argv[i], wcslen(argv[i]), o->pin_exe) != 0) {
                fwprintf(stderr, L"invalid --pin-exe\n");
                return -1;
            }
        } else if (wstreq(argv[i], L"--pin-qt") && i + 1 < argc) {
            if (parse_qt_pins(argv[++i], o->pin_qt) != 0) {
                fwprintf(stderr, L"invalid --pin-qt\n");
                return -1;
            }
        } else {
            fwprintf(stderr, L"unknown argument: %s\n", argv[i]);
            return -1;
        }
    }
    return 0;
}

/* ---------------- control dir files ---------------- */
static void join_path(wchar_t *dst, size_t cap, const wchar_t *dir, const wchar_t *leaf) {
    _snwprintf(dst, cap, L"%s\\%s", dir, leaf);
    dst[cap - 1] = 0;
}

static void join_path_a(wchar_t *dst, size_t cap, const wchar_t *dir, const char *leaf) {
    wchar_t wleaf[1024];
    MultiByteToWideChar(CP_UTF8, 0, leaf, -1, wleaf, 1023);
    join_path(dst, cap, dir, wleaf);
}

/* JSON string escaper (UTF-8 in, JSON out). */
static int json_escape(const char *s, char *dst, int cap) {
    int at = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p != 0; p++) {
        char tmp[8];
        int n;
        if (*p == '"' || *p == '\\') {
            n = snprintf(tmp, sizeof(tmp), "\\%c", *p);
        } else if (*p < 0x20) {
            n = snprintf(tmp, sizeof(tmp), "\\u%04x", *p);
        } else {
            tmp[0] = (char)*p;
            tmp[1] = 0;
            n = 1;
        }
        if (at + n >= cap)
            return -1;
        memcpy(dst + at, tmp, (size_t)n);
        at += n;
    }
    dst[at] = 0;
    return at;
}

/* Atomic state write: tmp + replace (mirrors probe's write_state). */
static int write_state(const wchar_t *dir, const char *session, const char *status,
                       DWORD target_pid, uint64_t target_start, const char *extra) {
    wchar_t tmp[32768], fin[32768];
    char body[4096], esc[1024];
    HANDLE f;
    DWORD written = 0;
    int n;
    join_path_a(tmp, 32767, dir, REFLOW_STATE_TMP);
    join_path_a(fin, 32767, dir, REFLOW_STATE_FILE);
    CreateDirectoryW(dir, NULL);
    if (json_escape(session, esc, sizeof(esc)) < 0)
        return -1;
    n = snprintf(body, sizeof(body),
                 "{\"status\":\"%s\",\"host_pid\":%lu,\"session_id\":\"%s\","
                 "\"target_pid\":%lu,\"target_start\":%llu%s}",
                 status, GetCurrentProcessId(), esc, (unsigned long)target_pid,
                 (unsigned long long)target_start, extra ? extra : "");
    if (n < 0 || n >= (int)sizeof(body))
        return -1;
    f = CreateFileW(tmp, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    if (!WriteFile(f, body, (DWORD)n, &written, NULL) || written != (DWORD)n
        || !FlushFileBuffers(f)) {
        CloseHandle(f);
        DeleteFileW(tmp);
        return -1;
    }
    CloseHandle(f);
    if (!MoveFileExW(tmp, fin, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(tmp);
        return -1;
    }
    return 0;
}

static int write_text_file(const wchar_t *dir, const char *leaf, const char *text) {
    wchar_t path[32768];
    HANDLE f;
    DWORD written = 0;
    size_t n = strlen(text);
    join_path_a(path, 32767, dir, leaf);
    CreateDirectoryW(dir, NULL);
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    if (n > 0 && (!WriteFile(f, text, (DWORD)n, &written, NULL) || written != n)) {
        CloseHandle(f);
        return -1;
    }
    CloseHandle(f);
    return 0;
}

/* Session-scoped stop check. The stop file carries the session id it targets,
 * so one session's teardown never detaches another session's helper through
 * the shared control dir. A legacy "restore-and-detach" file (manual --stop,
 * older launchers, unknown writers) still detaches every holder, and an
 * unreadable stop file fails safe toward detaching. */
static int stop_for_session(const wchar_t *dir, const char *session) {
    wchar_t path[32768];
    HANDLE f;
    DWORD got = 0;
    char content[256];
    size_t len;
    join_path_a(path, 32767, dir, REFLOW_STOP_FILE);
    f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    if (!ReadFile(f, content, sizeof(content) - 1, &got, NULL)) {
        CloseHandle(f);
        return 1;
    }
    CloseHandle(f);
    len = (size_t)got;
    while (len > 0 && (content[len - 1] == '\n' || content[len - 1] == '\r'
                       || content[len - 1] == ' ' || content[len - 1] == '\t'))
        len--;
    content[len] = 0;
    if (strcmp(content, REFLOW_STOP_CONTENT) == 0)
        return 1;
    if (session != NULL && session[0] != 0 && strcmp(content, session) == 0)
        return 1;
    return 0;
}

/* ---------------- target verification ---------------- */
static int image_path_of(DWORD pid, wchar_t *out, size_t cap) {
    HANDLE h;
    DWORD len = (DWORD)cap;
    h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (h == NULL)
        return -1;
    if (!QueryFullProcessImageNameW(h, 0, out, &len)) {
        CloseHandle(h);
        return -1;
    }
    CloseHandle(h);
    return 0;
}

static const wchar_t *base_name(const wchar_t *path) {
    const wchar_t *s = wcsrchr(path, L'\\');
    return s ? s + 1 : path;
}

static int hash_matches_file(const wchar_t *path, const char *expected_hex) {
    unsigned char digest[32];
    char hex[65];
    if (sha256_file(path, digest) != 0)
        return 0;
    hex_of(digest, hex);
    return _stricmp(hex, expected_hex) == 0;
}

/* Verifies the target image: exact exe name + pinned exe hash + pinned
 * Qt DLL hashes (mirrors probe's verified_image). Pins come from the host
 * when given (both or neither), otherwise from the build's profile pins. */
static int verified_image(DWORD pid, const Options *o, wchar_t *dir_out, size_t dir_cap) {
    static const wchar_t *dlls[4] = {L"Qt6Core.dll", L"Qt6Gui.dll", L"Qt6Qml.dll", L"Qt6Quick.dll"};
    const char *pins[4] = {PIN_QT_CORE, PIN_QT_GUI, PIN_QT_QML, PIN_QT_QUICK};
    const char *pin_exe = PIN_EXE_SHA256;
    wchar_t image[32768], dir[32768], dll[32768];
    if ((o->pin_exe[0] != 0) != (o->pin_qt[0][0] != 0)) {
        fprintf(stderr, "--pin-exe and --pin-qt must be given together\n");
        return -1;
    }
    if (o->pin_exe[0] != 0) {
        pin_exe = o->pin_exe;
        for (int i = 0; i < 4; i++)
            pins[i] = o->pin_qt[i];
    }
    if (image_path_of(pid, image, 32767) != 0) {
        fprintf(stderr, "cannot query target image\n");
        return -1;
    }
    if (_wcsicmp(base_name(image), L"kakaotalkui.exe") != 0) {
        fprintf(stderr, "Unexpected executable name\n");
        return -1;
    }
    if (!hash_matches_file(image, pin_exe)) {
        fprintf(stderr, "Unverified executable hash\n");
        return -1;
    }
    wcsncpy(dir, image, 32767);
    dir[32767] = 0;
    {
        wchar_t *slash = wcsrchr(dir, L'\\');
        if (slash == NULL)
            return -1;
        *slash = 0;
    }
    for (int i = 0; i < 4; i++) {
        join_path(dll, 32767, dir, dlls[i]);
        if (!hash_matches_file(dll, pins[i])) {
            fprintf(stderr, "Unverified Qt DLL\n");
            return -1;
        }
    }
    wcsncpy(dir_out, dir, dir_cap - 1);
    dir_out[dir_cap - 1] = 0;
    return 0;
}

typedef struct {
    DWORD pid;
    DWORD found;
    int count;
} PidScan;

static BOOL CALLBACK scan_process_window(HWND hwnd, LPARAM lp) {
    PidScan *s = (PidScan *)lp;
    DWORD wpid = 0;
    wchar_t title[512], cls[256];
    GetWindowThreadProcessId(hwnd, &wpid);
    if (wpid == s->pid && GetWindow(hwnd, GW_OWNER) == NULL && IsWindowVisible(hwnd)) {
        if (GetWindowTextW(hwnd, title, 512) > 0 && GetClassNameW(hwnd, cls, 256) > 0) {
            if (wcscmp(title, L"\uCE74\uCE74\uC624\uD1A1") == 0) {
                s->found = s->pid;
                s->count++;
            }
        }
    }
    return TRUE;
}

/* Auto-discovers the single running KakaoTalkUI.exe (mirrors probe). */
static int discover_pid(void) {
    DWORD pids[4096], got = 0;
    int matches = 0, winner = -1;
    if (!EnumProcesses(pids, sizeof(pids), &got))
        return -1;
    for (DWORD i = 0; i < got / sizeof(DWORD); i++) {
        wchar_t image[32768];
        if (image_path_of(pids[i], image, 32767) != 0)
            continue;
        if (_wcsicmp(base_name(image), L"kakaotalkui.exe") != 0)
            continue;
        /* Must own a visible main window to be a candidate. */
        {
            PidScan s;
            s.pid = pids[i];
            s.found = 0;
            s.count = 0;
            EnumWindows(scan_process_window, (LPARAM)&s);
            if (s.count < 1)
                continue;
        }
        matches++;
        winner = (int)pids[i];
    }
    return matches == 1 ? winner : -1;
}

typedef struct {
    DWORD pid;
    HWND found[8];
    int count;
} MainScan;

static BOOL CALLBACK scan_main_window(HWND hwnd, LPARAM lp) {
    MainScan *s = (MainScan *)lp;
    DWORD wpid = 0;
    wchar_t title[512], cls[256];
    size_t len;
    GetWindowThreadProcessId(hwnd, &wpid);
    if (wpid != s->pid)
        return TRUE;
    if (GetWindow(hwnd, GW_OWNER) != NULL)
        return TRUE;
    if (GetWindowTextW(hwnd, title, 512) == 0)
        return TRUE;
    if (GetClassNameW(hwnd, cls, 256) == 0)
        return TRUE;
    if (wcscmp(title, L"\uCE74\uCE74\uC624\uD1A1") != 0)
        return TRUE;
    if (wcsncmp(cls, L"Qt6", 3) != 0)
        return TRUE;
    len = wcslen(cls);
    if (len < 11 || wcscmp(cls + len - 11, L"QWindowIcon") != 0)
        return TRUE;
    if (s->count < 8)
        s->found[s->count++] = hwnd;
    return TRUE;
}

/* Discovers the verified main window (mirrors probe's discover_main_window). */
static HWND discover_main_window(DWORD pid) {
    MainScan s;
    s.pid = pid;
    s.count = 0;
    EnumWindows(scan_main_window, (LPARAM)&s);
    if (s.count != 1)
        return NULL;
    return s.found[0];
}

/* ---------------- injection ---------------- */
typedef struct {
    HANDLE target;
    HMODULE payload_base; /* in the TARGET address space */
    FARPROC entry;        /* ReflowOp address in the TARGET */
    /* Set when a remote op outlived its wait: that thread may still run
     * payload code, so the payload must stay loaded and its control block
     * must not be freed (a leak beats a crash inside KakaoTalk). */
    int unload_unsafe;
} Session;

/* Consecutive GUI-marshal timeouts the hold loop tolerates before giving
 * up. A busy GUI thread (heavy load, resume from sleep) is transient; a
 * replaced Loader is not, and is reported immediately. */
#define MAINTAIN_MARSHAL_TOLERANCE 6

/* Restore settle window after the hold loop lost the owned lineage.
 * KakaoTalk rebuilds its main content after resume from (modern) standby
 * or a relogin; a restore issued mid-rebuild is refused as ambiguous or
 * incomplete even though our Loader is already gone. Retrying briefly lets
 * the rebuilt tree report the replacement (RES_STALE) instead of leaving a
 * sticky RESTORE_FAILED. Stays well under the host's RESTORE_WAIT (15 s). */
#define RESTORE_SETTLE_MS 8000
#define RESTORE_SETTLE_STEP_MS 1000

static int restore_settled(int rc, const ReflowBlock *b) {
    return (rc == RES_OK && b->status == RES_OK) || (rc == RES_STALE && b->status == RES_STALE);
}

/* Refusal blocks carry only structural stage names (no titles or chat
 * text), so they are safe for runtime.log triage. */
static void print_refusal(const char *what, int rc, const ReflowBlock *b) {
    int len = (b->json_len > 0 && b->json_len < REFLOW_JSON_CAP) ? (int)b->json_len : 0;
    if (len > 200)
        len = 200;
    fprintf(stderr, "%s refused (rc %d, status %d)%s%.*s\n", what, rc, b->status,
            len > 0 ? ": " : "", len, b->json);
}

/* All helpers in this Windows session serialize by target PID, even
 * when diagnostics use a different control directory. */
static HANDLE acquire_target_lock(DWORD pid) {
    wchar_t name[96];
    HANDLE mutex;
    DWORD wait;
    _snwprintf(name, 96, L"Local\\KakaoTalkQt6Reflow-%lu", (unsigned long)pid);
    mutex = CreateMutexW(NULL, FALSE, name);
    if (mutex == NULL)
        return NULL;
    wait = WaitForSingleObject(mutex, 0);
    if (wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED) {
        CloseHandle(mutex);
        return NULL;
    }
    /* Owned until process exit, including every early-return path. */
    return mutex;
}

/* Timeout is not termination. Only completed threads release their argument. */
static int finish_remote_load(HANDLE target, void *path, HANDLE thread, DWORD timeout,
                              DWORD *code) {
    DWORD wait = WaitForSingleObject(thread, timeout);
    *code = 0;
    if (wait != WAIT_OBJECT_0) {
        CloseHandle(thread);
        fprintf(stderr, "remote LoadLibrary did not finish; path buffer retained\n");
        return -1;
    }
    if (!GetExitCodeThread(thread, code))
        *code = 0;
    CloseHandle(thread);
    VirtualFreeEx(target, path, 0, MEM_RELEASE);
    return *code != 0 ? 0 : -1;
}

static int inject_payload(HANDLE target, const wchar_t *dll_path, Session *s) {
    SIZE_T path_bytes = (wcslen(dll_path) + 1) * sizeof(wchar_t);
    void *remote_path;
    HANDLE thread;
    DWORD code = 0;
    HMODULE mods[1024];
    DWORD needed = 0;
    s->target = target;
    s->payload_base = NULL;
    s->entry = NULL;
    /* Never unload another session's DLL: it may still own GUI work.
     * Exact-path resolution below supports other loaded copies safely. */
    remote_path = VirtualAllocEx(target, NULL, path_bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (remote_path == NULL) {
        fprintf(stderr, "remote alloc failed\n");
        return -1;
    }
    if (!WriteProcessMemory(target, remote_path, dll_path, path_bytes, NULL)) {
        fprintf(stderr, "remote write failed\n");
        VirtualFreeEx(target, remote_path, 0, MEM_RELEASE);
        return -1;
    }
    thread = CreateRemoteThread(target, NULL, 0,
                                (LPTHREAD_START_ROUTINE)LoadLibraryW, remote_path, 0, NULL);
    if (thread == NULL) {
        fprintf(stderr, "remote LoadLibrary failed to start\n");
        VirtualFreeEx(target, remote_path, 0, MEM_RELEASE);
        return -1;
    }
    if (finish_remote_load(target, remote_path, thread, 30000, &code) != 0) {
        fprintf(stderr, "remote LoadLibrary failed\n");
        return -1;
    }
    /* Resolve ReflowOp in the target: match the EXACT staged path
     * (never a stale previously-loaded copy). */
    if (EnumProcessModules(target, mods, sizeof(mods), &needed)) {
        wchar_t name[1024];
        for (DWORD i = 0; i < needed / sizeof(HMODULE); i++) {
            if (GetModuleFileNameExW(target, mods[i], name, 1023) == 0)
                continue;
            if (_wcsicmp(name, dll_path) != 0)
                continue;
            s->payload_base = mods[i];
            break;
        }
    }
    if (s->payload_base == NULL) {
        fprintf(stderr, "payload module not found after load\n");
        return -1;
    }
    {
        HMODULE local = LoadLibraryExW(dll_path, NULL, DONT_RESOLVE_DLL_REFERENCES);
        FARPROC local_entry;
        uintptr_t rva;
        if (local == NULL) {
            fprintf(stderr, "cannot resolve payload entry\n");
            return -1;
        }
        local_entry = GetProcAddress(local, "ReflowOp");
        if (local_entry == NULL) {
            FreeLibrary(local);
            fprintf(stderr, "payload has no ReflowOp export\n");
            return -1;
        }
        rva = (uintptr_t)local_entry - (uintptr_t)local;
        FreeLibrary(local);
        s->entry = (FARPROC)((uintptr_t)s->payload_base + rva);
    }
    return 0;
}

static int unload_payload(Session *s) {
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    FARPROC free_lib;
    HANDLE thread;
    DWORD wait;
    if (s->payload_base == NULL)
        return 0;
    if (s->unload_unsafe) {
        fprintf(stderr, "payload left loaded: a remote op is still running\n");
        s->payload_base = NULL;
        return -1;
    }
    /* FreeLibrary's address is identical across processes (system DLL). */
    free_lib = GetProcAddress(k32, "FreeLibrary");
    if (free_lib == NULL)
        return -1;
    thread = CreateRemoteThread(s->target, NULL, 0, (LPTHREAD_START_ROUTINE)free_lib,
                                s->payload_base, 0, NULL);
    if (thread == NULL)
        return -1;
    wait = WaitForSingleObject(thread, 15000);
    CloseHandle(thread);
    s->payload_base = NULL;
    return wait == WAIT_OBJECT_0 ? 0 : -1;
}

/* Runs one op inside the target and reads the block back. */
static int run_remote_op(Session *s, ReflowBlock *b) {
    void *remote;
    HANDLE thread;
    DWORD wait, code = 0;
    remote = VirtualAllocEx(s->target, NULL, sizeof(ReflowBlock), MEM_COMMIT | MEM_RESERVE,
                            PAGE_READWRITE);
    if (remote == NULL) {
        fprintf(stderr, "remote block alloc failed\n");
        return -1;
    }
    if (!WriteProcessMemory(s->target, remote, b, sizeof(ReflowBlock), NULL)) {
        fprintf(stderr, "remote block write failed\n");
        VirtualFreeEx(s->target, remote, 0, MEM_RELEASE);
        return -1;
    }
    thread = CreateRemoteThread(s->target, NULL, 0, (LPTHREAD_START_ROUTINE)s->entry, remote, 0,
                                NULL);
    if (thread == NULL) {
        fprintf(stderr, "remote op failed to start\n");
        VirtualFreeEx(s->target, remote, 0, MEM_RELEASE);
        return -1;
    }
    wait = WaitForSingleObject(thread, 30000);
    GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    if (wait != WAIT_OBJECT_0) {
        /* The op thread may still write into the block: keep it. */
        fprintf(stderr, "remote op timed out\n");
        s->unload_unsafe = 1;
        return -1;
    }
    {
        SIZE_T got = 0;
        if (!ReadProcessMemory(s->target, remote, b, sizeof(ReflowBlock), &got)
            || got != sizeof(ReflowBlock)) {
            fprintf(stderr, "remote block readback failed\n");
            VirtualFreeEx(s->target, remote, 0, MEM_RELEASE);
            return -1;
        }
    }
    VirtualFreeEx(s->target, remote, 0, MEM_RELEASE);
    if (b->json_len >= REFLOW_JSON_CAP)
        return -1;
    b->json[REFLOW_JSON_CAP - 1] = 0;
    return (int)code;
}

/* ---------------- payload DLL staging ---------------- */
/* The DLL travels inside this EXE as resource 1/"REFLOWDLL" and is
 * hash-pinned next to the running image (same pattern reflow.rs uses
 * for the EXE itself). */
static int stage_payload_dll(const wchar_t *dir, wchar_t *dll_path_out, size_t cap) {
    HRSRC res;
    HGLOBAL g;
    const void *bytes;
    DWORD size;
    unsigned char digest[32];
    char hex[65];
    ReflowSha256 c;
    HANDLE f;
    DWORD written = 0;
    res = FindResourceW(NULL, MAKEINTRESOURCEW(1), L"REFLOWDLL");
    if (res == NULL) {
        fprintf(stderr, "payload resource missing\n");
        return -1;
    }
    g = LoadResource(NULL, res);
    if (g == NULL)
        return -1;
    bytes = LockResource(g);
    size = SizeofResource(NULL, res);
    if (bytes == NULL || size < 1024)
        return -1;
    reflow_sha256_init(&c);
    reflow_sha256_update(&c, bytes, size);
    reflow_sha256_final(&c, digest);
    hex_of(digest, hex);
    {
        char leaf[128];
        wchar_t wleaf[128];
        snprintf(leaf, sizeof(leaf), "qt6-reflow-payload-%.16s.dll", hex);
        MultiByteToWideChar(CP_UTF8, 0, leaf, -1, wleaf, 127);
        join_path(dll_path_out, cap, dir, wleaf);
    }
    {
        unsigned char have[32];
        if (sha256_file(dll_path_out, have) == 0 && memcmp(have, digest, 32) == 0)
            return 0;
    }
    CreateDirectoryW(dir, NULL);
    {
        wchar_t tmp[32768];
        join_path_a(tmp, 32767, dir, "payload-tmp.dll");
        f = CreateFileW(tmp, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
        if (f == INVALID_HANDLE_VALUE)
            return -1;
        if (!WriteFile(f, bytes, size, &written, NULL) || written != size) {
            CloseHandle(f);
            return -1;
        }
        CloseHandle(f);
        if (!MoveFileExW(tmp, dll_path_out, MOVEFILE_REPLACE_EXISTING))
            return -1;
    }
    return 0;
}

/* Exclusive single-flight lock (mirrors probe's msvcrt LK_NBLCK). */
static int acquire_lock(const wchar_t *dir, HANDLE *out) {
    wchar_t path[32768];
    HANDLE f;
    OVERLAPPED ov;
    join_path_a(path, 32767, dir, REFLOW_LOCK_FILE);
    CreateDirectoryW(dir, NULL);
    f = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    memset(&ov, 0, sizeof(ov));
    if (!LockFileEx(f, LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, 0, 1, 0, &ov)) {
        CloseHandle(f);
        return -1;
    }
    *out = f;
    return 0;
}

static volatile LONG g_ctrl_break = 0;

static BOOL WINAPI ctrl_handler(DWORD type) {
    if (type == CTRL_C_EVENT || type == CTRL_BREAK_EVENT || type == CTRL_CLOSE_EVENT) {
        InterlockedExchange(&g_ctrl_break, 1);
        return TRUE;
    }
    return FALSE;
}

/* Geometry verification after apply (mirrors probe's fences). */
static int verify_reflow_geometry(double main_w0, double main_h0, double content_h0,
                                  const ReflowBlock *after) {
    if (after->main_w != main_w0 || after->main_h != main_h0)
        return -1;
    if (after->loader_visible)
        return -1;
    if (fabs(after->content_h - after->main_h) > 1.0)
        return -1;
    if (after->content_h <= content_h0)
        return -1;
    return 0;
}

static void print_block_json(const ReflowBlock *b) {
    if (b->json_len > 0 && b->json_len < REFLOW_JSON_CAP)
        printf("%.*s\n", b->json_len, b->json);
    fflush(stdout);
}

int wmain(int argc, wchar_t **argv) {
    Options o;
    wchar_t target_dir[32768], dll_path[32768];
    HANDLE lock = NULL, target = NULL, parent = NULL, target_lock = NULL;
    Session sess;
    HWND hwnd;
    DWORD pid;
    uint64_t target_start = 0;
    ReflowBlock before, after, insp, app;
    int exit_code = 0;
    memset(&sess, 0, sizeof(sess));
    if (parse_options(argc, argv, &o) != 0)
        return 2;
    if (o.protocol_version) {
        printf(REFLOW_PROTOCOL "\n");
        return 0;
    }
    if (o.control_dir[0] == 0) {
        /* Frozen default mirrors probe's evidence/private; the Rust
         * launcher always passes --control-dir. */
        wchar_t exe[32768];
        GetModuleFileNameW(NULL, exe, 32767);
        wcsncpy(o.control_dir, exe, 32767);
        {
            wchar_t *s = wcsrchr(o.control_dir, L'\\');
            if (s != NULL)
                *s = 0;
        }
    }
    if (o.stop) {
        CreateDirectoryW(o.control_dir, NULL);
        if (write_text_file(o.control_dir, REFLOW_STOP_FILE, REFLOW_STOP_CONTENT) != 0) {
            fprintf(stderr, "cannot write stop file\n");
            return 1;
        }
        printf("Requested runtime reflow restore and detach.\n");
        return 0;
    }
    if (o.hold && !o.apply) {
        fprintf(stderr, "--hold requires --apply\n");
        return 2;
    }
    if (o.test_enforcement && !o.apply) {
        fprintf(stderr, "--test-enforcement requires --apply\n");
        return 2;
    }
    if (o.test_gates) {
        int gate = reflow_test_gates();
        printf("{\"valid_candidate_accepted\":%s,\"qt_property_writes\":0}\n",
               gate == 0 ? "true" : "false");
        if (gate != 0) {
            fprintf(stderr, "Fence test failed: case %d\n", gate);
            return 1;
        }
        return 0;
    }
    if (o.parent_pid != 0) {
        parent = OpenProcess(SYNCHRONIZE, FALSE, (DWORD)o.parent_pid);
        if (parent == NULL) {
            fprintf(stderr, "Native launcher is no longer running\n");
            return 1;
        }
    }
    if (o.pid < 0) {
        o.pid = discover_pid();
        if (o.pid < 0) {
            fprintf(stderr, "Expected one running KakaoTalkUI.exe\n");
            return 1;
        }
    }
    pid = (DWORD)o.pid;
    if (verified_image(pid, &o, target_dir, 32767) != 0)
        return 1;
    /* Apply AND inspect must serialize by target, independent of control
     * directory. Otherwise diagnostics can unload or race a held session. */
    target_lock = acquire_target_lock(pid);
    if (target_lock == NULL) {
        fprintf(stderr, "Another reflow session owns this target; stop it before inspecting or applying\n");
        return 1;
    }
    if (o.hwnd != 0) {
        DWORD wpid = 0;
        hwnd = (HWND)(uintptr_t)o.hwnd;
        GetWindowThreadProcessId(hwnd, &wpid);
        if (wpid != pid || !IsWindow(hwnd)) {
            fprintf(stderr, "Given HWND does not belong to the target\n");
            return 1;
        }
    } else {
        hwnd = discover_main_window(pid);
        if (hwnd == NULL) {
            fprintf(stderr, "Expected one verified main window\n");
            return 1;
        }
    }
    if (o.apply) {
        if (acquire_lock(o.control_dir, &lock) != 0) {
            fprintf(stderr, "A runtime reflow experiment is already active\n");
            return 1;
        }
        if (!stop_for_session(o.control_dir, o.session_id)) {
            wchar_t stop[32768];
            join_path_a(stop, 32767, o.control_dir, REFLOW_STOP_FILE);
            DeleteFileW(stop);
        }
    }
    if (stage_payload_dll(o.control_dir, dll_path, 32767) != 0)
        return 1;
    /* The loader reports backslashes; normalize once for exact matching. */
    for (wchar_t *p = dll_path; *p != 0; p++)
        if (*p == L'/')
            *p = L'\\';
    target = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_VM_OPERATION | PROCESS_VM_WRITE
                             | PROCESS_VM_READ | PROCESS_QUERY_INFORMATION | SYNCHRONIZE,
                         FALSE, pid);
    if (target == NULL) {
        fprintf(stderr, "cannot open target process\n");
        return 1;
    }
    /* PID recycle fence: re-resolve the image for the opened PID and require
     * the pinned executable again before injecting. The window between
     * verified_image and here is small, but a recycled PID must never lead
     * into a foreign process. A recycled PID running the same verified
     * KakaoTalk build converges through the payload fences. */
    {
        wchar_t now[32768];
        const char *pin = (o.pin_exe[0] != 0) ? o.pin_exe : PIN_EXE_SHA256;
        if (image_path_of(pid, now, 32767) != 0
            || _wcsicmp(base_name(now), L"kakaotalkui.exe") != 0
            || !hash_matches_file(now, pin)) {
            fprintf(stderr, "target image changed after verification; refusing to inject\n");
            CloseHandle(target);
            if (parent != NULL)
                CloseHandle(parent);
            return 1;
        }
    }
    if (inject_payload(target, dll_path, &sess) != 0)
        return 1;
    memset(&insp, 0, sizeof(insp));
    insp.op = OP_INSPECT;
    insp.hwnd = (uint64_t)(uintptr_t)hwnd;
    if (run_remote_op(&sess, &insp) != RES_OK || insp.status != RES_OK) {
        fprintf(stderr, "initial inspect refused (status %d json_len=%u nodes=%d incomplete=%d)\n",
                insp.status, insp.json_len, insp.node_count, insp.incomplete);
        print_block_json(&insp);
        unload_payload(&sess);
        CloseHandle(target);
        if (parent != NULL)
            CloseHandle(parent);
        return 1;
    }
    if (write_text_file(o.control_dir, REFLOW_INSPECT_FILE, insp.json) != 0) {
        unload_payload(&sess);
        return 1;
    }
    print_block_json(&insp);
    if (!o.apply) {
        unload_payload(&sess);
        CloseHandle(target);
        if (parent != NULL)
            CloseHandle(parent);
        return 0;
    }
    /* Reuse the accepted inspect as the before snapshot. */
    memcpy(&before, &insp, sizeof(before));
    {
        double main_w0, main_h0, content_h0;
        int failed = 0;
        /* Set when the hold loop's maintain lost the owned lineage. */
        int lineage_lost = 0;
        memset(&app, 0, sizeof(app));
        if (!insp.loader_visible) {
            fprintf(stderr, "Loader already hidden without ownership; restart KakaoTalk before applying\n");
            unload_payload(&sess);
            return 1;
        }
        {
            FILETIME created, exited, kernel, user;
            if (GetProcessTimes(target, &created, &exited, &kernel, &user))
                target_start = ((uint64_t)created.dwHighDateTime << 32) | created.dwLowDateTime;
            if (stop_for_session(o.control_dir, o.session_id)
                || (parent != NULL && WaitForSingleObject(parent, 0) == WAIT_OBJECT_0)) {
                if (write_state(o.control_dir, o.session_id, ST_DETACHED, pid, target_start, NULL) != 0)
                    exit_code = 1;
                goto detach_only;
            }
            if (write_state(o.control_dir, o.session_id, ST_APPLY_PENDING, pid, target_start, NULL) != 0) {
                fprintf(stderr, "Cannot record pending reflow; no Qt properties were changed\n");
                exit_code = 1;
                goto detach_only;
            }
        }
        app.op = OP_APPLY;
        app.hwnd = (uint64_t)(uintptr_t)hwnd;
        int apply_rc = run_remote_op(&sess, &app);
        if (apply_rc != RES_OK || app.status != RES_OK) {
            fprintf(stderr, "apply refused (status %d)\n", app.status);
            if (app.loader_ptr != 0 || sess.unload_unsafe || apply_rc < 0 || app.status != apply_rc)
                goto restore_and_fail;
            if (write_state(o.control_dir, o.session_id, ST_DETACHED, pid, target_start, NULL) != 0)
                fprintf(stderr, "Could not clear pending reflow state\n");
            exit_code = 1;
            goto detach_only;
        }
        main_w0 = app.main_w;
        main_h0 = app.main_h;
        content_h0 = app.content_h;
        Sleep(1000);
        memset(&after, 0, sizeof(after));
        after.op = OP_INSPECT;
        after.hwnd = (uint64_t)(uintptr_t)hwnd;
        if (run_remote_op(&sess, &after) != RES_OK || after.status != RES_OK) {
            fprintf(stderr, "post-apply inspect refused\n");
            goto restore_and_fail;
        }
        if (verify_reflow_geometry(main_w0, main_h0, content_h0, &after) != 0) {
            fprintf(stderr, "Reflow geometry verification failed; restoring\n");
            goto restore_and_fail;
        }
        {
            char extra[REFLOW_JSON_CAP + 256];
            int n = snprintf(extra, sizeof(extra),
                             ",\"before\":%s,\"after\":%s,\"status\":\"%s\",\"geometry_verified\":true",
                             before.json_len ? before.json : "null", after.json_len ? after.json : "null",
                             ST_APPLIED);
            if (n < 0 || n >= (int)sizeof(extra)) {
                /* Diagnostic artifact only: never silently ship cut JSON. */
                snprintf(extra, sizeof(extra), ",\"status\":\"%s\",\"truncated\":true",
                         ST_APPLIED);
            }
            /* before/after can exceed the state buffer; the full result
             * goes to the artifact file, the state stays small. */
            if (write_text_file(o.control_dir, REFLOW_APPLY_FILE, extra) != 0) {
                goto restore_and_fail;
            }
            printf("%s\n", extra);
            fflush(stdout);
        }
        if (o.test_enforcement) {
            ReflowBlock show, maint, corrected;
            memset(&show, 0, sizeof(show));
            show.op = OP_SET_VISIBLE;
            show.hwnd = (uint64_t)(uintptr_t)hwnd;
            show.loader_ptr = app.loader_ptr;
            show.value = 1;
            if (run_remote_op(&sess, &show) != RES_OK || show.status != RES_OK) {
                fprintf(stderr, "enforcement probe refused\n");
                goto restore_and_fail;
            }
            Sleep(800);
            memset(&maint, 0, sizeof(maint));
            maint.op = OP_MAINTAIN;
            maint.hwnd = (uint64_t)(uintptr_t)hwnd;
            maint.loader_ptr = app.loader_ptr;
            if (run_remote_op(&sess, &maint) != RES_OK) {
                fprintf(stderr, "enforcement maintain failed\n");
                goto restore_and_fail;
            }
            printf("{\"maintain_valid\":%d,\"maintenance_count\":%d}\n", maint.valid,
                   maint.maintenance_count);
            /* Let the QML layout settle (polish frame) before re-measuring;
             * production maintain re-checks continuously anyway. */
            Sleep(1000);
            memset(&corrected, 0, sizeof(corrected));
            corrected.op = OP_INSPECT;
            corrected.hwnd = (uint64_t)(uintptr_t)hwnd;
            if (run_remote_op(&sess, &corrected) != RES_OK || corrected.status != RES_OK) {
                fprintf(stderr, "enforcement re-inspect refused\n");
                goto restore_and_fail;
            }
            print_block_json(&corrected);
            if (corrected.loader_visible
                || fabs(corrected.content_h - corrected.main_h) > 1.0) {
                fprintf(stderr, "Visibility enforcement failed; restoring\n");
                goto restore_and_fail;
            }
            printf("{\"enforcement_corrected\":true}\n");
        }
        if (write_state(o.control_dir, o.session_id, ST_APPLIED, pid, target_start,
                        ",\"geometry_verified\":true") != 0)
            goto restore_and_fail;
        if (o.hold) {
            int tick = 0;
            int marshal_misses = 0;
            SetConsoleCtrlHandler(ctrl_handler, TRUE);
            printf("Holding native QML reflow. Ctrl+C restores the Loader and detaches.\n");
            /* stdout goes to a file (fully buffered): flush now so later
             * stderr diagnostics stay last in runtime.log, which the host
             * quotes as the failure reason. */
            fflush(stdout);
            for (;;) {
                if (g_ctrl_break || stop_for_session(o.control_dir, o.session_id))
                    break;
                if (parent != NULL && WaitForSingleObject(parent, 0) == WAIT_OBJECT_0)
                    break;
                if (WaitForSingleObject(target, 0) == WAIT_OBJECT_0) {
                    if (write_state(o.control_dir, o.session_id, ST_DETACHED, pid, target_start, NULL) != 0)
                        exit_code = 1;
                    goto detach_only;
                }
                Sleep(200);
                if (++tick % 3 == 0) {
                    ReflowBlock m;
                    int op_rc;
                    memset(&m, 0, sizeof(m));
                    m.op = OP_MAINTAIN;
                    m.hwnd = (uint64_t)(uintptr_t)hwnd;
                    m.loader_ptr = app.loader_ptr;
                    m.maintenance_count = 0;
                    op_rc = run_remote_op(&sess, &m);
                    if (op_rc == RES_MARSHAL_TIMEOUT && !sess.unload_unsafe
                        && ++marshal_misses < MAINTAIN_MARSHAL_TOLERANCE) {
                        fprintf(stderr, "maintain: GUI busy (marshal timeout %d/%d), retrying\n",
                                marshal_misses, MAINTAIN_MARSHAL_TOLERANCE);
                        continue;
                    }
                    if (op_rc != RES_OK || !m.valid) {
                        char extra[160];
                        lineage_lost = 1;
                        print_refusal("maintain", op_rc, &m);
                        snprintf(extra, sizeof(extra),
                                 ",\"reason\":\"%s\"",
                                 op_rc == RES_MARSHAL_TIMEOUT ? "marshal-timeout"
                                 : op_rc == RES_OK            ? "loader-invalid"
                                                              : "remote-op-failed");
                        write_state(o.control_dir, o.session_id, ST_REIDENTIFY, pid, target_start, extra);
                        break;
                    }
                    marshal_misses = 0;
                }
            }
            SetConsoleCtrlHandler(ctrl_handler, FALSE);
        }
        goto restore_tail;
restore_and_fail:
        failed = 1;
        goto restore_tail;
restore_tail: {
            ReflowBlock res, fin;
            int res_rc;
            memset(&res, 0, sizeof(res));
            res.op = OP_RESTORE;
            res.hwnd = (uint64_t)(uintptr_t)hwnd;
            res.loader_ptr = app.loader_ptr;
            res.value = 1; /* original visibility was visible */
            if (sess.unload_unsafe) {
                /* An earlier op is still running inside the target and owns
                 * the payload's call slot and walk buffers. Another op could
                 * race it or report its result as ours: report the restore
                 * as not done (the next launch adopts the live layout). */
                fprintf(stderr, "Restore skipped: a remote op is still running in the target\n");
                write_state(o.control_dir, o.session_id, ST_RESTORE_FAILED, pid, target_start,
                            ",\"reason\":\"op-stuck\"");
                failed = 1;
                goto restore_cleanup;
            }
            res_rc = run_remote_op(&sess, &res);
            if (lineage_lost && !restore_settled(res_rc, &res)) {
                ULONGLONG until = GetTickCount64() + RESTORE_SETTLE_MS;
                int target_gone = 0;
                while (!restore_settled(res_rc, &res) && !sess.unload_unsafe
                       && GetTickCount64() < until) {
                    DWORD wpid = 0;
                    print_refusal("restore", res_rc, &res);
                    if (WaitForSingleObject(target, RESTORE_SETTLE_STEP_MS) == WAIT_OBJECT_0) {
                        target_gone = 1;
                        break;
                    }
                    memset(&res, 0, sizeof(res));
                    res.op = OP_RESTORE;
                    /* A recreated native main window must not pin the retry to
                     * a dead HWND: the payload then picks the target's one main
                     * window, and restore still acts only on our exact Loader. */
                    GetWindowThreadProcessId(hwnd, &wpid);
                    res.hwnd = (IsWindow(hwnd) && wpid == pid) ? (uint64_t)(uintptr_t)hwnd : 0;
                    res.loader_ptr = app.loader_ptr;
                    res.value = 1;
                    res_rc = run_remote_op(&sess, &res);
                }
                if (target_gone) {
                    if (write_state(o.control_dir, o.session_id, ST_DETACHED, pid, target_start, NULL) != 0)
                        failed = 1;
                    goto restore_cleanup;
                }
            }
            if (res_rc == RES_STALE && res.status == RES_STALE) {
                /* The validated live tree holds a different Loader: ours is
                 * gone and the new one was never hidden by us. */
                fprintf(stderr, "Loader replaced by KakaoTalk; nothing to restore\n");

                if (write_state(o.control_dir, o.session_id, ST_REPLACED, pid, target_start, NULL) != 0)
                    failed = 1;
            } else if (res_rc != RES_OK || res.status != RES_OK) {
                print_refusal("restore", res_rc, &res);
                fprintf(stderr, "Restore failed; restart KakaoTalk to reset its original QML\n");

                write_state(o.control_dir, o.session_id, ST_RESTORE_FAILED, pid, target_start, NULL);
                failed = 1;
            } else {
                Sleep(300);
                memset(&fin, 0, sizeof(fin));
                fin.op = OP_INSPECT;
                /* The payload echoes the main window it acted on. */
                fin.hwnd = res.hwnd;
                if (run_remote_op(&sess, &fin) != RES_OK || fin.status != RES_OK
                    || fin.loader_ptr != app.loader_ptr || !fin.loader_visible) {
                    fprintf(stderr, "Restore postcondition not confirmed\n");
                    write_state(o.control_dir, o.session_id, ST_RESTORE_FAILED, pid, target_start, NULL);
                    failed = 1;
                } else {
                    if (write_text_file(o.control_dir, REFLOW_RESTORED_FILE, fin.json) == 0)
                        print_block_json(&fin);

                    if (write_state(o.control_dir, o.session_id, ST_RESTORED, pid, target_start, NULL) != 0)
                        failed = 1;
                }
            }
restore_cleanup:
            unload_payload(&sess);
            {
                wchar_t stop[32768];
                join_path_a(stop, 32767, o.control_dir, REFLOW_STOP_FILE);
                DeleteFileW(stop);
            }
            if (lock != NULL) {
                UnlockFile(lock, 0, 0, 1, 0);
                CloseHandle(lock);
            }
            CloseHandle(target);
            if (parent != NULL)
                CloseHandle(parent);
            return failed ? 1 : 0;
        }
detach_only:
        unload_payload(&sess);
        if (lock != NULL) {
            UnlockFile(lock, 0, 0, 1, 0);
            CloseHandle(lock);
        }
        CloseHandle(target);
        if (parent != NULL)
            CloseHandle(parent);
        return exit_code;
    }
    return 1;
}



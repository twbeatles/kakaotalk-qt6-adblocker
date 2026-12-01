#include "qtlive.h"

#include <stdio.h>
#include <string.h>
#include <wchar.h>

/* Exact signatures, proven live by the Frida agent. this-first for the
 * value-returned methods (RCX=this, RDX=out). */
typedef void *(*MetaObjectFn)(void *obj);
typedef const char *(*ClassNameFn)(void *mo);
typedef void (*AllWindowsFn)(void *out);
typedef void (*TitleFn)(void *wnd, void *out);
typedef void *(*ContentItemFn)(void *wnd);
typedef void (*ChildItemsFn)(void *item, void *out);
typedef void (*ClearQStringFn)(void *s);
typedef void *(*ContextForObjectFn)(const void *obj);
typedef void (*NameForObjectFn)(void *ctx, void *out, const void *obj);
typedef double (*WidthFn)(void *item);
typedef double (*HeightFn)(void *item);
typedef _Bool (*IsVisibleFn)(void *item);
typedef void (*SetVisibleFn)(void *item, _Bool v);
typedef void (*DeallocateFn)(void *header, int64_t a, int64_t elem_size);
typedef void *(*QObjectParentFn)(void *obj);

static struct {
    ClassNameFn class_name;
    AllWindowsFn all_windows;
    TitleFn title;
    ContentItemFn content_item;
    ChildItemsFn child_items;
    ClearQStringFn clear_qstring;
    ContextForObjectFn context_for_object;
    NameForObjectFn name_for_object;
    WidthFn width;
    HeightFn height;
    IsVisibleFn is_visible;
    SetVisibleFn set_visible;
    DeallocateFn deallocate;
    QObjectParentFn parent;
} g_qt;
static int g_ready = 0;

static void *get_proc(const wchar_t *dll, const char *name) {
    HMODULE m = GetModuleHandleW(dll);
    if (m == NULL)
        return NULL;
    return (void *)GetProcAddress(m, name);
}

/* Lowercases in place (ASCII + BMP naive fold is enough for path compare;
 * do a full _wcslwr for correctness). */
static int path_under_dir(const wchar_t *path, const wchar_t *dir, const wchar_t *leaf) {
    wchar_t a[32768], b[32768];
    wcsncpy(a, path, 32767);
    a[32767] = 0;
    _snwprintf(b, 32767, L"%s\\%s", dir, leaf);
    b[32767] = 0;
    return _wcsicmp(a, b) == 0;
}

static int verify_module(const wchar_t *leaf, const wchar_t *image_dir) {
    HMODULE m = GetModuleHandleW(leaf);
    wchar_t path[32768];
    if (m == NULL)
        return -1;
    if (GetModuleFileNameW(m, path, 32767) == 0)
        return -1;
    if (!path_under_dir(path, image_dir, leaf))
        return -1;
    return 0;
}

int qt_init(const wchar_t *image_dir) {
    if (verify_module(L"Qt6Core.dll", image_dir) != 0)
        return RES_QT_MISSING;
    if (verify_module(L"Qt6Gui.dll", image_dir) != 0)
        return RES_QT_MISSING;
    if (verify_module(L"Qt6Quick.dll", image_dir) != 0)
        return RES_QT_MISSING;
    if (verify_module(L"Qt6Qml.dll", image_dir) != 0)
        return RES_QT_MISSING;
    g_qt.class_name = (ClassNameFn)get_proc(L"Qt6Core.dll", "?className@QMetaObject@@QEBAPEBDXZ");
    g_qt.all_windows =
        (AllWindowsFn)get_proc(L"Qt6Gui.dll", "?allWindows@QGuiApplication@@SA?AV?$QList@PEAVQWindow@@@@XZ");
    g_qt.title = (TitleFn)get_proc(L"Qt6Gui.dll", "?title@QWindow@@QEBA?AVQString@@XZ");
    g_qt.content_item =
        (ContentItemFn)get_proc(L"Qt6Quick.dll", "?contentItem@QQuickWindow@@QEBAPEAVQQuickItem@@XZ");
    g_qt.child_items = (ChildItemsFn)get_proc(
        L"Qt6Quick.dll", "?childItems@QQuickItem@@QEBA?AV?$QList@PEAVQQuickItem@@@@XZ");
    g_qt.clear_qstring = (ClearQStringFn)get_proc(L"Qt6Core.dll", "?clear@QString@@QEAAXXZ");
    g_qt.context_for_object = (ContextForObjectFn)get_proc(
        L"Qt6Qml.dll", "?contextForObject@QQmlEngine@@SAPEAVQQmlContext@@PEBVQObject@@@Z");
    g_qt.name_for_object = (NameForObjectFn)get_proc(
        L"Qt6Qml.dll", "?nameForObject@QQmlContext@@QEBA?AVQString@@PEBVQObject@@@Z");
    g_qt.width = (WidthFn)get_proc(L"Qt6Quick.dll", "?width@QQuickItem@@QEBANXZ");
    g_qt.height = (HeightFn)get_proc(L"Qt6Quick.dll", "?height@QQuickItem@@QEBANXZ");
    g_qt.is_visible = (IsVisibleFn)get_proc(L"Qt6Quick.dll", "?isVisible@QQuickItem@@QEBA_NXZ");
    g_qt.set_visible =
        (SetVisibleFn)get_proc(L"Qt6Quick.dll", "?setVisible@QQuickItem@@QEAAX_N@Z");
    g_qt.deallocate =
        (DeallocateFn)get_proc(L"Qt6Core.dll", "?deallocate@QArrayData@@SAXPEAU1@_J1@Z");
    g_qt.parent = (QObjectParentFn)get_proc(L"Qt6Core.dll", "?parent@QObject@@QEBAPEAV1@XZ");
    if (!g_qt.class_name || !g_qt.all_windows || !g_qt.title || !g_qt.content_item
        || !g_qt.child_items || !g_qt.clear_qstring || !g_qt.context_for_object
        || !g_qt.name_for_object || !g_qt.width || !g_qt.height || !g_qt.is_visible
        || !g_qt.set_visible || !g_qt.deallocate || !g_qt.parent)
        return RES_QT_MISSING;
    g_ready = 1;
    return 0;
}

/* Value-returned QList<T*> layout, exactly as the agent reads it:
 * data pointer at +8, int64 size at +16, header at +0. */
static int qlist_items(const unsigned char buf[24], void **items, int cap) {
    void *data;
    int64_t size;
    memcpy(&data, buf + 8, 8);
    memcpy(&size, buf + 16, 8);
    if (size < 0 || size > QLIST_MAX_ITEMS)
        return -1;
    if (size > cap)
        return -1;
    /* Qt uses a null data pointer for a valid empty QList. Leaf items
     * therefore have no child storage; only nonempty null lists are bad. */
    if (size > 0 && data == NULL)
        return -1;
    for (int64_t i = 0; i < size; i++)
        memcpy(&items[i], (const char *)data + i * 8, 8);
    return (int)size;
}

/* Releases our reference of a value-returned QList (mirrors
 * ownedPointers: refcount check, atomic decrement, conditional free). */
static int qlist_release(const unsigned char buf[24]) {
    void *header;
    LONG rc;
    memcpy(&header, buf, 8);
    if (header == NULL)
        return 0;
    memcpy(&rc, header, 4);
    if (rc < 1)
        return -1;
    if (InterlockedDecrement((volatile LONG *)header) == 0)
        g_qt.deallocate(header, 8, 8);
    return 0;
}

/* QString layout as the agent reads it: data at +8, int64 size at +16. */
static int qstring_copy(const unsigned char buf[24], int64_t max, wchar_t *out, int out_cap) {
    void *data;
    int64_t size;
    memcpy(&data, buf + 8, 8);
    memcpy(&size, buf + 16, 8);
    if (size < 0 || size > max)
        return -1;
    if (size + 1 > out_cap)
        return -1;
    if (size > 0) {
        if (data == NULL)
            return -1;
        memcpy(out, data, (size_t)size * sizeof(wchar_t));
    }
    out[size] = 0;
    return 0;
}

static void utf16_to_ascii_id(const wchar_t *in, char *out, int cap) {
    int i = 0;
    while (in[i] != 0 && i + 1 < cap) {
        wchar_t c = in[i];
        out[i] = (c < 128) ? (char)c : '?';
        i++;
    }
    out[i] = 0;
}

static int live_class_name(void *obj, char *out, int cap) {
    void **vfptr;
    MetaObjectFn meta;
    const char *name;
    if (!g_ready || obj == NULL)
        return -1;
    memcpy(&vfptr, obj, 8);
    if (vfptr == NULL)
        return -1;
    memcpy(&meta, vfptr, 8);
    if (meta == NULL)
        return -1;
    /* First virtual of every Q_OBJECT class is metaObject(). */
    name = g_qt.class_name(meta(obj));
    if (name == NULL)
        return -1;
    strncpy(out, name, (size_t)cap - 1);
    out[cap - 1] = 0;
    return 0;
}

static int live_qml_id(void *obj, char *out, int cap) {
    unsigned char namebuf[24];
    wchar_t wide[QMLID_MAX_UTF16 + 1];
    void *ctx;
    if (!g_ready || obj == NULL)
        return -1;
    ctx = g_qt.context_for_object(obj);
    if (ctx == NULL) {
        out[0] = 0;
        return 0;
    }
    memset(namebuf, 0, sizeof(namebuf));
    g_qt.name_for_object(ctx, namebuf, obj);
    if (qstring_copy(namebuf, QMLID_MAX_UTF16, wide, QMLID_MAX_UTF16 + 1) != 0) {
        g_qt.clear_qstring(namebuf);
        return -1;
    }
    g_qt.clear_qstring(namebuf);
    utf16_to_ascii_id(wide, out, cap);
    return 0;
}

int qt_geometry(uint64_t ptr, double *w, double *h, int *visible) {
    void *obj;
    if (!g_ready)
        return -1;
    memcpy(&obj, &ptr, 8);
    if (obj == NULL)
        return -1;
    *w = g_qt.width(obj);
    *h = g_qt.height(obj);
    *visible = g_qt.is_visible(obj) ? 1 : 0;
    return 0;
}

void qt_set_visible(uint64_t ptr, int value) {
    void *obj;
    if (!g_ready)
        return;
    memcpy(&obj, &ptr, 8);
    if (obj == NULL)
        return;
    g_qt.set_visible(obj, value ? (_Bool)1 : (_Bool)0);
}

/* Walk state for the iterative DFS. */
typedef struct {
    void *obj;
    int depth;
    int parent;
} WalkFrame;

static int node_seen(void **seen, int n, void *obj) {
    for (int i = 0; i < n; i++)
        if (seen[i] == obj)
            return 1;
    return 0;
}

static const char *g_walk_diag = "walk";

const char *qt_walk_diag(void) { return g_walk_diag; }

static int qt_walk_body(ReflowNode *nodes, int *count, int *incomplete) {
    unsigned char winbuf[24];
    /* Static: a window-heavy session can exceed a few hundred top-level
     * windows; fencing the whole walk there is needlessly broad.
     * 4096 entries still bound the walk (see the other static buffers). */
    static void *windows[4096];
    void *mains[8];
    int nmain = 0, n = 0, limited = 0;
    int nw;
    *count = 0;
    *incomplete = 0;
    if (!g_ready)
        return RES_QT_MISSING;
    memset(winbuf, 0, sizeof(winbuf));
    g_walk_diag = "walk:windows";
    g_qt.all_windows(winbuf);
    nw = qlist_items(winbuf, windows, 4096);
    /* Always release even when decoding fails (no short-circuit leak). */
    if (qlist_release(winbuf) != 0 || nw < 0)
        return RES_FENCE;
    for (int i = 0; i < nw; i++) {
        unsigned char titlebuf[24];
        wchar_t title[TITLE_MAX_UTF16 + 1];
        memset(titlebuf, 0, sizeof(titlebuf));
        g_walk_diag = "walk:title";
        g_qt.title(windows[i], titlebuf);
        if (qstring_copy(titlebuf, TITLE_MAX_UTF16, title, TITLE_MAX_UTF16 + 1) != 0) {
            g_qt.clear_qstring(titlebuf);
            return RES_FENCE;
        }
        g_qt.clear_qstring(titlebuf);
        /* Compare locally; window titles never leave the process. */
        if (wcscmp(title, L"\uCE74\uCE74\uC624\uD1A1") == 0) {
            if (nmain < 8)
                mains[nmain++] = windows[i];
        }
    }
    g_walk_diag = "walk:main-count";
    if (nmain != 1)
        return RES_FENCE;
    {
        void *root;
        g_walk_diag = "walk:root";
        root = g_qt.content_item(mains[0]);
        /* Static: 8192 nodes would overflow a thread stack. Single
         * op at a time makes this safe (injector serializes ops). */
        static void *seen[WALK_MAX_NODES];
        static WalkFrame stack[WALK_MAX_NODES + 16];
        /* Child buffer sized to the decoder's own cap: an item with more
         * than a few hundred children (large Repeater) is valid and must
         * not fence the whole walk. Static for the same reason as above. */
        static void *kids[QLIST_MAX_ITEMS];
        int top = 0;
        if (root == NULL)
            return RES_FENCE;
        stack[top].obj = root;
        stack[top].depth = 0;
        stack[top].parent = -1;
        top++;
        while (top > 0 && n < WALK_MAX_NODES) {
            WalkFrame fr;
            unsigned char childbuf[24];
            int nk;
            char cls[128], id[64];
            top--;
            fr = stack[top];
            if (fr.depth > WALK_MAX_DEPTH) {
                limited = 1;
                continue;
            }
            if (fr.obj == NULL || node_seen(seen, n, fr.obj))
                continue;
            seen[n] = fr.obj;
            g_walk_diag = "walk:class";
            if (live_class_name(fr.obj, cls, sizeof(cls)) != 0)
                return RES_FENCE;
            g_walk_diag = "walk:qml-id";
            if (live_qml_id(fr.obj, id, sizeof(id)) != 0)
                return RES_FENCE;
            nodes[n].ptr = 0;
            memcpy(&nodes[n].ptr, &fr.obj, 8);
            nodes[n].parent = fr.parent;
            strncpy(nodes[n].id, id, sizeof(nodes[n].id) - 1);
            nodes[n].id[sizeof(nodes[n].id) - 1] = 0;
            strncpy(nodes[n].cls, cls, sizeof(nodes[n].cls) - 1);
            nodes[n].cls[sizeof(nodes[n].cls) - 1] = 0;
            nodes[n].width = 0;
            nodes[n].height = 0;
            nodes[n].visible = 0;
            {
                int me = n;
                n++;
                memset(childbuf, 0, sizeof(childbuf));
                g_walk_diag = "walk:children";
                g_qt.child_items(fr.obj, childbuf);
                nk = qlist_items(childbuf, kids, QLIST_MAX_ITEMS);
                if (qlist_release(childbuf) != 0 || nk < 0)
                    return RES_FENCE;
                for (int k = nk - 1; k >= 0; k--) {
                    if (top < (int)(sizeof(stack) / sizeof(stack[0]))) {
                        stack[top].obj = kids[k];
                        stack[top].depth = fr.depth + 1;
                        stack[top].parent = me;
                        top++;
                    } else {
                        limited = 1;
                    }
                }
            }
        }
        if (top > 0 || n >= WALK_MAX_NODES)
            limited = 1;
    }
    *count = n;
    *incomplete = limited;
    return 0;
}

/* SEH wrapper: the walk dereferences target-process Qt structures that may
 * be corrupt. An access violation here must fence the round (no mutation),
 * never crash the target process. Partial `nodes` output is ignored by the
 * caller on nonzero return (payload.c: walk_and_validate). */
int qt_walk(ReflowNode *nodes, int *count, int *incomplete) {
    __try {
        return qt_walk_body(nodes, count, incomplete);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        if (count != NULL)
            *count = 0;
        if (incomplete != NULL)
            *incomplete = 1;
        return RES_FENCE;
    }
}

#define WM_APP_REFLOW_RUN (WM_APP + 0x3F1)
#define GUI_OP_TIMEOUT_MS 5000

/* GUI-thread marshal via a thread-local Windows hook (mirrors the agent,
 * which hooks message dispatch instead of subclassing). A sent private
 * message makes the target thread run our work synchronously inside
 * SendMessageTimeout; no subclass state is left behind.
 *
 * Lifetime contract: the call lives in static storage and its state is
 * claimed atomically; a caller arriving while another call is in flight
 * is refused (RES_FENCE, "marshal-busy") instead of sharing it. When the send times out, the sender either abandons
 * a call the GUI thread has not started (the hook then skips it) or waits
 * for the one it is running. The sender never returns while work() still
 * runs, so ctx (the caller's frame) and this DLL stay valid. */
#define MARSHAL_IDLE 0
#define MARSHAL_PENDING 1
#define MARSHAL_RUNNING 2
#define MARSHAL_DONE 3
#define MARSHAL_ABANDONED 4
/* Claimed by a caller that is still filling g_call: the hook ignores it. */
#define MARSHAL_SETUP 5

static struct {
    HWND hwnd;
    qt_work_fn work;
    void *ctx;
    int status;
} g_call;
static volatile LONG g_call_state = MARSHAL_IDLE;
static HHOOK g_hook = NULL;
static char g_infra_diag[64] = "";

const char *qt_infra_diag(void) {
    return g_infra_diag;
}

static LRESULT CALLBACK reflow_hook_proc(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION) {
        CWPSTRUCT *m = (CWPSTRUCT *)lp;
        if (m->message == WM_APP_REFLOW_RUN && m->hwnd == g_call.hwnd
            && InterlockedCompareExchange(&g_call_state, MARSHAL_RUNNING, MARSHAL_PENDING)
                   == MARSHAL_PENDING) {
            g_call.status = g_call.work(g_call.ctx);
            InterlockedExchange(&g_call_state, MARSHAL_DONE);
        }
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

int qt_run_on_gui(HWND hwnd, qt_work_fn work, void *ctx) {
    HMODULE self = NULL;
    DWORD tid;
    LRESULT send_rc;
    LONG state;
    if (hwnd == NULL || work == NULL)
        return RES_FENCE;
    tid = GetWindowThreadProcessId(hwnd, NULL);
    if (tid == 0) {
        snprintf(g_infra_diag, sizeof(g_infra_diag), "hook-tid:%lu",
                 (unsigned long)GetLastError());
        return RES_FENCE;
    }
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                                | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)&reflow_hook_proc, &self)
        || self == NULL) {
        snprintf(g_infra_diag, sizeof(g_infra_diag), "hook-self:%lu",
                 (unsigned long)GetLastError());
        return RES_FENCE;
    }
    /* Single flight, enforced here rather than assumed: a remote op that
     * outlived the injector's wait may still own g_call (and the static
     * walk buffers). A second caller must not overwrite its state, steal
     * its status, or replace its hook handle. */
    if (InterlockedCompareExchange(&g_call_state, MARSHAL_SETUP, MARSHAL_IDLE) != MARSHAL_IDLE) {
        snprintf(g_infra_diag, sizeof(g_infra_diag), "marshal-busy");
        return RES_FENCE;
    }
    g_call.hwnd = hwnd;
    g_call.work = work;
    g_call.ctx = ctx;
    g_call.status = RES_FENCE;
    InterlockedExchange(&g_call_state, MARSHAL_PENDING);
    g_hook = SetWindowsHookExW(WH_CALLWNDPROC, reflow_hook_proc, self, tid);
    if (g_hook == NULL) {
        snprintf(g_infra_diag, sizeof(g_infra_diag), "hook-set:%lu",
                 (unsigned long)GetLastError());
        InterlockedExchange(&g_call_state, MARSHAL_IDLE);
        return RES_FENCE;
    }
    send_rc = SendMessageTimeoutW(hwnd, WM_APP_REFLOW_RUN, 0, 0, SMTO_NORMAL, GUI_OP_TIMEOUT_MS,
                                  NULL);
    if (send_rc == 0)
        snprintf(g_infra_diag, sizeof(g_infra_diag), "hook-send:%lu",
                 (unsigned long)GetLastError());
    /* Close the call before unhooking: a hook entry racing the unhook (or
     * the late delivery of a timed-out message) then sees a non-PENDING
     * state and skips. A call the GUI thread already runs must finish
     * before ctx and this module may go away. */
    state = InterlockedCompareExchange(&g_call_state, MARSHAL_ABANDONED, MARSHAL_PENDING);
    while (state == MARSHAL_RUNNING) {
        Sleep(5);
        state = InterlockedCompareExchange(&g_call_state, MARSHAL_RUNNING, MARSHAL_RUNNING);
    }
    UnhookWindowsHookEx(g_hook);
    g_hook = NULL;
    InterlockedExchange(&g_call_state, MARSHAL_IDLE);
    if (state == MARSHAL_DONE)
        return g_call.status;
    if (send_rc == 0)
        return RES_MARSHAL_TIMEOUT;
    snprintf(g_infra_diag, sizeof(g_infra_diag), "hook-skipped");
    return RES_FENCE;
}

typedef struct {
    DWORD pid;
    HWND found[8];
    int count;
} EnumCtx;

static BOOL CALLBACK enum_main_window(HWND hwnd, LPARAM lp) {
    EnumCtx *ctx = (EnumCtx *)lp;
    DWORD wpid = 0;
    wchar_t title[512], cls[256];
    if (GetWindowThreadProcessId(hwnd, &wpid) != 0 && wpid != ctx->pid)
        return TRUE;
    if (wpid != ctx->pid)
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
    {
        size_t len = wcslen(cls);
        if (len < 11 || wcscmp(cls + len - 11, L"QWindowIcon") != 0)
            return TRUE;
    }
    if (ctx->count < 8)
        ctx->found[ctx->count++] = hwnd;
    return TRUE;
}

HWND qt_discover_main(void) {
    EnumCtx ctx;
    ctx.pid = GetCurrentProcessId();
    ctx.count = 0;
    EnumWindows(enum_main_window, (LPARAM)&ctx);
    if (ctx.count != 1)
        return NULL;
    return ctx.found[0];
}

static int starts_with_ascii(const char *s, const char *prefix) {
    size_t n = strlen(prefix);
    return strncmp(s, prefix, n) == 0;
}

/* Walk-up body: runs under SEH; any fault means the owned subtree died. */
static int maintain_body(uint64_t loader_ptr, int *rehidden) {
    void *loader = NULL, *column = NULL, *main = NULL;
    char cls[128], id[64];
    memcpy(&loader, &loader_ptr, 8);
    if (loader == NULL)
        return 0;
    /* Level 0: the owned loader itself. */
    if (live_class_name(loader, cls, sizeof(cls)) != 0 || strcmp(cls, "QQuickLoader") != 0)
        return 0;
    if (live_qml_id(loader, id, sizeof(id)) != 0 || strcmp(id, "bannerLoader") != 0)
        return 0;
    /* Level 1: the spanning column. */
    column = g_qt.parent(loader);
    if (column == NULL)
        return 0;
    if (live_class_name(column, cls, sizeof(cls)) != 0
        || strcmp(cls, "QQuickColumnLayout") != 0)
        return 0;
    /* Level 2: main content with its QML id. */
    main = g_qt.parent(column);
    if (main == NULL)
        return 0;
    if (live_class_name(main, cls, sizeof(cls)) != 0
        || !starts_with_ascii(cls, "MainWindowContent_QMLTYPE_"))
        return 0;
    if (live_qml_id(main, id, sizeof(id)) != 0 || strcmp(id, "mainWindowContent") != 0)
        return 0;
    /* Re-hide when the binding re-showed the loader. */
    if (g_qt.is_visible(loader)) {
        g_qt.set_visible(loader, (_Bool)0);
        *rehidden = 1;
    }
    return 1;
}

int qt_maintain_owned(uint64_t loader_ptr, int *rehidden) {
    int ok = 0;
    if (!g_ready)
        return 0;
    *rehidden = 0;
    /* MSVC-only: a dangling owned pointer must fail closed, never crash
     * the target. (The build script requires MSVC.) */
    __try {
        ok = maintain_body(loader_ptr, rehidden);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        ok = 0;
    }
    return ok;
}

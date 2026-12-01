/* Native reflow payload DLL (runs inside the verified target process).
 *
 * Single exported entry (ReflowOp) driven by the injector over one remote
 * thread per operation. All Qt work runs on the GUI thread through the
 * subclass marshal in qtlive.c. No background threads, no file IO here:
 * the injector owns every state file and every decision.
 */
#include <windows.h>

#include <stdio.h>
#include <string.h>

#include "qtlive.h"
#include "reflow_proto.h"
#include "validate.h"

/* Compile-time layout check (portable idiom; MSVC C accepts this). */
typedef char reflow_block_size_check[(sizeof(ReflowBlock) == 65640) ? 1 : -1];

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved) {
    (void)self;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH)
        DisableThreadLibraryCalls((HMODULE)self);
    return TRUE;
}

static ReflowNode g_nodes[WALK_MAX_NODES];

/* Minimal JSON escaper for ids/classes (normally [A-Za-z0-9_]). */
static int emit_escaped(char *dst, int cap, int at, const char *s) {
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
    return at;
}

static int emit_report_json(ReflowBlock *b, const ReflowReport *r, const ReflowCandidate *c) {
    int idx[4];
    int at = 0, n;
    idx[0] = c->main_idx;
    idx[1] = c->content_idx;
    idx[2] = c->loader_idx;
    idx[3] = c->banner_idx;
    /* Truncation is a fence failure: the accounting below assumes every
     * byte landed (`at` must never pass the buffer). Inputs are fixed-size
     * today, so this is hardening, not a live-path change. */
    n = snprintf(b->json, sizeof(b->json), "{\"pid\":%lu,\"node_count\":%d,\"incomplete\":%d,\"relevant\":[",
                 GetCurrentProcessId(), r->count, r->incomplete);
    if (n < 0 || n >= (int)sizeof(b->json))
        return -1;
    at = n;
    for (int k = 0; k < 4; k++) {
        const ReflowNode *nd = &r->nodes[idx[k]];
        n = snprintf(b->json + at, sizeof(b->json) - (size_t)at, "%s{\"qml_id\":\"", k == 0 ? "" : ",");
        if (n < 0 || at + n >= (int)sizeof(b->json))
            return -1;
        at += n;
        at = emit_escaped(b->json, (int)sizeof(b->json), at, nd->id);
        if (at < 0)
            return -1;
        n = snprintf(b->json + at, sizeof(b->json) - (size_t)at, "\",\"class\":\"");
        if (n < 0 || at + n >= (int)sizeof(b->json))
            return -1;
        at += n;
        at = emit_escaped(b->json, (int)sizeof(b->json), at, nd->cls);
        if (at < 0)
            return -1;
        n = snprintf(b->json + at, sizeof(b->json) - (size_t)at,
                     "\",\"width\":%.1f,\"height\":%.1f,\"visible\":%s}", nd->width, nd->height,
                     nd->visible ? "true" : "false");
        if (n < 0 || at + n >= (int)sizeof(b->json))
            return -1;
        at += n;
    }
    n = snprintf(b->json + at, sizeof(b->json) - (size_t)at, "]}");
    if (n < 0 || at + n >= (int)sizeof(b->json))
        return -1;
    at += n;
    b->json_len = (uint32_t)at;
    return 0;
}

typedef struct {
    ReflowBlock *b;
    ReflowReport report;
    ReflowCandidate cand;
    char diag[128];
    char deep[512];
} OpCtx;

/* Refusal with a breadcrumb for the injector log (no Qt writes). */
#define DENY(o, code, msg)                                                                       \
    do {                                                                                         \
        snprintf((o)->diag, sizeof((o)->diag), "%s", msg);                                        \
        return (code);                                                                           \
    } while (0)

/* Reads geometry for the four fenced nodes. Must run on the GUI thread. */
static int read_fenced_geometry(ReflowCandidate *c) {
    int idx[4];
    idx[0] = c->main_idx;
    idx[1] = c->content_idx;
    idx[2] = c->loader_idx;
    idx[3] = c->banner_idx;
    for (int k = 0; k < 4; k++) {
        ReflowNode *nd = &g_nodes[idx[k]];
        if (qt_geometry(nd->ptr, &nd->width, &nd->height, &nd->visible) != 0)
            return RES_FENCE;
    }
    return RES_OK;
}

static void describe_deepest(OpCtx *o);

/* Shared walk+validate prelude. Runs on the GUI thread. Geometry for
 * the fenced nodes is read BEFORE validation (mirrors the agent, which
 * measures the relevant nodes during inspect). */
static int walk_and_validate(OpCtx *o) {
    int count = 0, incomplete = 0, rc;
    int main_i, content_i, loader_i, banner_i;
    int geom_idx[4];
    rc = qt_walk(g_nodes, &count, &incomplete);
    if (rc != 0)
        DENY(o, rc, qt_walk_diag());
    o->report.nodes = g_nodes;
    o->report.count = count;
    o->report.incomplete = incomplete;
    o->b->node_count = count;
    o->b->incomplete = incomplete;
    if (reflow_find_ids(&o->report, &main_i, &content_i, &loader_i, &banner_i) == RES_OK) {
        geom_idx[0] = main_i;
        geom_idx[1] = content_i;
        geom_idx[2] = loader_i;
        geom_idx[3] = banner_i;
        for (int k = 0; k < 4; k++) {
            ReflowNode *nd = &g_nodes[geom_idx[k]];
            if (qt_geometry(nd->ptr, &nd->width, &nd->height, &nd->visible) != 0)
                DENY(o, RES_FENCE, "pre-geometry");
        }
    }
    {
        const char *detail = "";
        rc = reflow_validate(&o->report, &o->cand, &detail);
        if (rc != RES_OK) {
            /* Best-effort metrics for fence triage (geometry may be stale). */
            double lw = -1, lh = -1, mw = -1, dummy_d = 0;
            int dummy_i = 0;
            if (detail != NULL
                && (strcmp(detail, "height") == 0 || strcmp(detail, "width") == 0)) {
                int li = -1, mi = -1;
                for (int i = 0; i < o->report.count; i++) {
                    if (strcmp(o->report.nodes[i].id, "bannerLoader") == 0)
                        li = i;
                    if (strcmp(o->report.nodes[i].id, "mainWindowContent") == 0)
                        mi = i;
                }
                if (li >= 0)
                    qt_geometry(o->report.nodes[li].ptr, &lw, &lh, &dummy_i);
                if (mi >= 0)
                    qt_geometry(o->report.nodes[mi].ptr, &mw, &dummy_d, &dummy_i);
            }
            snprintf(o->diag, sizeof(o->diag), "%s:%s:n=%d:loader=%.0fx%.0f:mainw=%.0f",
                     rc == RES_INCOMPLETE ? "validate:incomplete"
                                          : rc == RES_AMBIGUOUS ? "validate:ambiguous"
                                                                : "validate:fence",
                     detail ? detail : "", count, lw, lh, mw);
            if (rc == RES_INCOMPLETE)
                describe_deepest(o);
            return rc;
        }
    }
    return RES_OK;
}

/* Pre-order numbering guarantees parent indices precede children, so node
 * depth is computable by chaining up. Records the deepest ancestor chain
 * (garbage-pointer chains look nothing like QML class chains). */
static void describe_deepest(OpCtx *o) {
    int depth_of[WALK_MAX_NODES];
    int best = 0, best_depth = 0;
    char *at = o->deep;
    size_t left = sizeof(o->deep);
    int chain[24];
    int n = 0, i;
    for (i = 0; i < o->report.count; i++) {
        int p = o->report.nodes[i].parent;
        depth_of[i] = (p < 0 || p >= i) ? 0 : depth_of[p] + 1;
        if (depth_of[i] > best_depth) {
            best_depth = depth_of[i];
            best = i;
        }
    }
    for (i = best; i >= 0 && n < 24;) {
        chain[n++] = i;
        {
            int p = o->report.nodes[i].parent;
            if (p < 0 || p >= i)
                break;
            i = p;
        }
    }
    for (i = n - 1; i >= 0 && left > 16; i--) {
        const char *cls = o->report.nodes[chain[i]].cls;
        int w = snprintf(at, left, "%s%s", at == o->deep ? "" : ">", cls);
        /* Fit-or-stop: `snprintf` returns the would-be length, so adding an
         * unchecked `w` walks `at` past the buffer and underflows `left`
         * (a stack overflow in the target on deep chains). An entry that
         * does not fit ends the listing instead. */
        if (w < 0 || (size_t)w >= left)
            break;
        at += w;
        left -= (size_t)w;
    }
    snprintf(o->deep + strlen(o->deep), sizeof(o->deep) - strlen(o->deep), " (depth %d)",
             best_depth);
}

static int work_inspect(void *ctx) {
    OpCtx *o = (OpCtx *)ctx;
    int rc = walk_and_validate(o);
    if (rc != RES_OK)
        return rc;
    if (read_fenced_geometry(&o->cand) != RES_OK)
        DENY(o, RES_FENCE, "inspect:geometry");
    if (emit_report_json(o->b, &o->report, &o->cand) != 0)
        DENY(o, RES_FENCE, "inspect:emit");
    o->b->main_w = g_nodes[o->cand.main_idx].width;
    o->b->main_h = g_nodes[o->cand.main_idx].height;
    o->b->content_h = g_nodes[o->cand.content_idx].height;
    o->b->loader_w = g_nodes[o->cand.loader_idx].width;
    o->b->loader_h = g_nodes[o->cand.loader_idx].height;
    o->b->loader_visible = g_nodes[o->cand.loader_idx].visible;
    o->b->loader_ptr = g_nodes[o->cand.loader_idx].ptr;
    o->b->node_count = o->report.count;
    o->b->incomplete = o->report.incomplete;
    return RES_OK;
}

static int work_apply(void *ctx) {
    OpCtx *o = (OpCtx *)ctx;
    ReflowNode *loader;
    int rc = walk_and_validate(o);
    if (rc != RES_OK)
        return rc;
    if (o->b->loader_ptr != 0)
        DENY(o, RES_ALREADY_APPLIED, "apply:already");
    if (read_fenced_geometry(&o->cand) != RES_OK)
        DENY(o, RES_FENCE, "apply:geometry");
    if (!g_nodes[o->cand.main_idx].visible || !g_nodes[o->cand.loader_idx].visible)
        DENY(o, RES_NOT_VISIBLE, "apply:not-visible");
    loader = &g_nodes[o->cand.loader_idx];
    o->b->main_w = g_nodes[o->cand.main_idx].width;
    o->b->main_h = g_nodes[o->cand.main_idx].height;
    o->b->content_h = g_nodes[o->cand.content_idx].height;
    /* Publish ownership before a write: a later read/report can fail. */
    o->b->loader_ptr = loader->ptr;
    qt_set_visible(loader->ptr, 0);
    if (qt_geometry(loader->ptr, &o->b->loader_w, &o->b->loader_h, &o->b->loader_visible) != 0)
        return RES_FENCE;
    if (emit_report_json(o->b, &o->report, &o->cand) != 0)
        return RES_FENCE;
    o->b->node_count = o->report.count;
    return RES_OK;
}

static int work_restore(void *ctx) {
    OpCtx *o = (OpCtx *)ctx;
    ReflowNode *loader;
    int rc = walk_and_validate(o);
    if (rc != RES_OK)
        return rc;
    loader = &g_nodes[o->cand.loader_idx];
    /* Refuse stale-pointer restore (mirrors the agent's loader check). */
    if (loader->ptr != o->b->loader_ptr)
        DENY(o, RES_STALE, "restore:stale");
    qt_set_visible(loader->ptr, (int)o->b->value);
    return RES_OK;
}

static int work_maintain(void *ctx) {
    OpCtx *o = (OpCtx *)ctx;
    int rehidden = 0;
    /* Cheap walk-up check (no tree walk): identity of the owned lineage,
     * re-hide on binding re-show. Any fault/mismatch ends enforcement. */
    if (!qt_maintain_owned(o->b->loader_ptr, &rehidden)) {
        o->b->valid = 0;
        snprintf(o->diag, sizeof(o->diag), "maintain:invalid");
        return RES_OK;
    }
    o->b->valid = 1;
    if (rehidden)
        o->b->maintenance_count++;
    return RES_OK;
}

static int work_set_visible(void *ctx) {
    OpCtx *o = (OpCtx *)ctx;
    ReflowNode *loader;
    int rc = walk_and_validate(o);
    if (rc != RES_OK)
        return rc;
    loader = &g_nodes[o->cand.loader_idx];
    if (loader->ptr != o->b->loader_ptr)
        DENY(o, RES_STALE, "set-visible:stale");
    qt_set_visible(loader->ptr, (int)o->b->value);
    return RES_OK;
}

/* Exported entry. Called on a remote thread inside the target; every Qt
 * touch is marshalled to the GUI thread. image_dir is derived from the
 * host executable (the verified target itself). */
__declspec(dllexport) DWORD WINAPI ReflowOp(ReflowBlock *b) {
    OpCtx o;
    HWND main;
    wchar_t image_path[32768], image_dir[32768];
    DWORD dir_len;
    int rc;
    if (b == NULL)
        return RES_FENCE;
    memset(&o, 0, sizeof(o));
    o.b = b;
    b->status = RES_FENCE;
    if (GetModuleFileNameW(NULL, image_path, 32767) == 0) {
        snprintf(o.diag, sizeof(o.diag), "image-path");
        rc = RES_FENCE;
        goto refuse;
    }
    wcsncpy(image_dir, image_path, 32767);
    image_dir[32767] = 0;
    {
        wchar_t *slash = wcsrchr(image_dir, L'\\');
        if (slash == NULL)
            return RES_FENCE;
        *slash = 0;
    }
    dir_len = (DWORD)wcslen(image_dir);
    (void)dir_len;
    rc = qt_init(image_dir);
    if (rc != 0) {
        snprintf(o.diag, sizeof(o.diag), "qt-init");
        b->status = rc;
        goto refuse;
    }
    main = qt_discover_main();
    if (main == NULL) {
        snprintf(o.diag, sizeof(o.diag), "no-main");
        rc = RES_FENCE;
        b->status = rc;
        goto refuse;
    }
    if (b->hwnd != 0 && (uint64_t)(uintptr_t)main != b->hwnd) {
        snprintf(o.diag, sizeof(o.diag), "hwnd-mismatch");
        rc = RES_FENCE;
        b->status = rc;
        goto refuse;
    }
    b->hwnd = (uint64_t)(uintptr_t)main;
    switch (b->op) {
    case OP_INSPECT:
        rc = qt_run_on_gui(main, work_inspect, &o);
        break;
    case OP_APPLY:
        rc = qt_run_on_gui(main, work_apply, &o);
        break;
    case OP_RESTORE:
        rc = qt_run_on_gui(main, work_restore, &o);
        break;
    case OP_MAINTAIN:
        rc = qt_run_on_gui(main, work_maintain, &o);
        break;
    case OP_SET_VISIBLE:
        rc = qt_run_on_gui(main, work_set_visible, &o);
        break;
    default:
        snprintf(o.diag, sizeof(o.diag), "bad-op");
        rc = RES_FENCE;
        break;
    }
    if (rc == RES_MARSHAL_TIMEOUT)
        snprintf(o.diag, sizeof(o.diag), "marshal-timeout");
    if (rc == RES_FENCE && o.diag[0] == 0)
        snprintf(o.diag, sizeof(o.diag), "%s", qt_infra_diag()[0] ? qt_infra_diag() : "gui-infra");
    goto emit;
refuse:
    /* Early paths arrive with rc already set. */
emit:
    if (b->json_len == 0 && o.diag[0] != 0) {
        int n;
        if (o.deep[0] != 0)
            n = snprintf(b->json, sizeof(b->json),
                         "{\"refusal\":%d,\"stage\":\"%s\",\"deepest\":\"%s\"}", rc, o.diag, o.deep);
        else
            n = snprintf(b->json, sizeof(b->json), "{\"refusal\":%d,\"stage\":\"%s\"}", rc,
                         o.diag);
        if (n > 0)
            b->json_len = (uint32_t)n;
    }
    b->status = rc;
    return (DWORD)rc;
}



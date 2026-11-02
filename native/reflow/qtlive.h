/* Live Qt access layer (payload side, runs inside the target process).
 *
 * Mirrors scripts/experimental/qt_reflow_agent.js line for line in intent:
 * same exports, same struct offsets, same guards. Every unexpected layout
 * fails closed before any Qt property write.
 *
 * No Qt headers or SDK: the target's own Qt6 DLLs are used through
 * GetProcAddress with the exact MSVC x64 signatures the agent proved live.
 * Argument order follows the working evidence (this-first, out-second for
 * the value-returned Qt methods).
 */
#ifndef QTLIVE_H
#define QTLIVE_H

#include <windows.h>

#include "reflow_proto.h"

/* Resolves the Qt proc table and verifies every Qt module is loaded from
 * image_dir (anti-spoof fence, mirrors the agent's path check).
 * Returns 0 on success. */
int qt_init(const wchar_t *image_dir);

/* Walks the live visual tree: exactly one "KakaoTalk" QQuickWindow,
 * then its contentItem's visual children (depth/index capped).
 * Fills nodes up to WALK_MAX_NODES; sets *incomplete when the walk was
 * cut short. Geometry is NOT read here (only id/class/parent).
 * Returns 0 on success, RES_* on refusal. */
int qt_walk(ReflowNode *nodes, int *count, int *incomplete);
/* Structural failure stage only; never includes window titles or QML text. */
const char *qt_walk_diag(void);

/* Reads width/height/visible for one live item. Returns 0 on success. */
int qt_geometry(uint64_t ptr, double *w, double *h, int *visible);

/* Fast maintain check: walks UP from the owned loader (no tree walk).
 * Verifies the loader, column and main identities, then re-hides the
 * loader when shown (*rehidden=1). Any fault or mismatch returns 0
 * (invalid). Must run on the GUI thread. MSVC SEH only. */
int qt_maintain_owned(uint64_t loader_ptr, int *rehidden);

/* Hides/shows one live item. No validation; callers must pass fenced
 * pointers only. */
void qt_set_visible(uint64_t ptr, int value);

/* Runs work(ctx) on the GUI thread that owns hwnd via a temporary
 * thread-local WH_CALLWNDPROC hook + sent private message (mirrors the
 * agent's GUI dispatch). 5s send timeout. Returns work's status, or
 * RES_MARSHAL_TIMEOUT when the GUI thread never started the work. Never
 * returns while work is still running (ctx must stay valid until then).
 * One call at a time per process. */
typedef int (*qt_work_fn)(void *ctx);
int qt_run_on_gui(HWND hwnd, qt_work_fn work, void *ctx);
/* Last marshal infrastructure failure label (valid after gui-infra). */
const char *qt_infra_diag(void);

/* Discovers the verified main window of the current process
 * (EnumWindows + owner/title/class fences, exactly one).
 * Returns NULL when refused. */
HWND qt_discover_main(void);

#endif

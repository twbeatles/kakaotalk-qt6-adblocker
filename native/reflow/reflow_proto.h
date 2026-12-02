/* Native Qt reflow helper: shared protocol constants and structures.
 *
 * Drop-in replacement for the Frida/Python helper. The external contract
 * (CLI flags, state files, statuses, fences) is identical so the Rust
 * launcher (crates/qt6-app/src/reflow.rs) needs no changes.
 *
 * Safety posture mirrors scripts/experimental/qt_reflow_agent.js:
 * structural/geometric fences must ALL pass before any Qt property write.
 * Any unexpected layout fails closed with a precise error; nothing is
 * touched.
 */
#ifndef REFLOW_PROTO_H
#define REFLOW_PROTO_H

#include <stdint.h>

/* /2: adds LOADER_REPLACED and refuses remote ops after a stuck op.
 * /3: image pins come from the host (--pin-exe/--pin-qt) so a KakaoTalk
 *     self-update signed by the trusted publisher keeps working; the build
 *     pins stay as the fallback when no pins are given. */
#define REFLOW_PROTOCOL "qt6-reflow/3"

/* State files inside the control dir (same names as the Python helper). */
#define REFLOW_STATE_FILE "qt-reflow-state.json"
#define REFLOW_STATE_TMP "qt-reflow-state.tmp"
#define REFLOW_STOP_FILE "qt-reflow.stop"
#define REFLOW_LOCK_FILE "qt-reflow-runtime.lock"
#define REFLOW_INSPECT_FILE "qt-reflow-inspect.json"
#define REFLOW_APPLY_FILE "qt-reflow-apply.json"
#define REFLOW_RESTORED_FILE "qt-reflow-restored.json"
#define REFLOW_GATES_FILE "qt-reflow-gates.json"
#define REFLOW_STOP_CONTENT "restore-and-detach"

/* State statuses (same vocabulary). */
#define ST_APPLY_PENDING "APPLY_PENDING"
#define ST_APPLIED "APPLIED_EXPERIMENT"
#define ST_RESTORED "RESTORED"
#define ST_DETACHED "TARGET_DETACHED"
#define ST_REIDENTIFY "REIDENTIFY_REQUIRED"
#define ST_RESTORE_FAILED "RESTORE_FAILED"
/* The owned Loader no longer exists in the live tree (KakaoTalk rebuilt
 * its content): nothing of ours is left to restore. Clean, not a failure;
 * the launcher re-applies to the new Loader at once. */
#define ST_REPLACED "LOADER_REPLACED"

/* Tree walk bounds. Raised over the agent's 1200/14: a populated chat
 * list holds thousands of legitimate delegate nodes nested deeper than
 * 14 (verified real QML chains, e.g. ContactList delegates). One-shot
 * walks only (maintain uses walk-up); buffers are static, not stacked. */
#define WALK_MAX_NODES 8192
#define WALK_MAX_DEPTH 64
#define QLIST_MAX_ITEMS 10000
#define QMLID_MAX_UTF16 128
#define TITLE_MAX_UTF16 512

/* Geometry fences (mirror validateCandidate). */
#define LOADER_MIN_HEIGHT 80.0
#define LOADER_MAX_HEIGHT 220.0
#define WIDTH_TOLERANCE 1.0

/* Remote op codes (injector -> payload control block). */
#define OP_INSPECT 1
#define OP_APPLY 2
#define OP_RESTORE 3
#define OP_MAINTAIN 4
#define OP_SET_VISIBLE 5

/* Op result codes. */
#define RES_OK 0
#define RES_FENCE 1
#define RES_AMBIGUOUS 2
#define RES_INCOMPLETE 3
#define RES_STALE 4
#define RES_MARSHAL_TIMEOUT 5
#define RES_QT_MISSING 6
#define RES_ALREADY_APPLIED 7
#define RES_NOT_VISIBLE 8

/* Observed QML node (validator input). Pointer identity preserved as u64
 * so parent-chain checks are exact pointer comparisons like the agent. */
typedef struct {
    uint64_t ptr;
    int parent; /* index into the node array, -1 for the walked root */
    char id[64];
    char cls[128];
    double width;
    double height;
    int visible;
} ReflowNode;

typedef struct {
    ReflowNode *nodes;
    int count;
    int incomplete;
} ReflowReport;

/* Indices of the four fenced nodes inside a validated report. */
typedef struct {
    int main_idx;
    int content_idx;
    int loader_idx;
    int banner_idx;
} ReflowCandidate;

/* Remote control block shared with the target process. Fixed size;
 * the injector writes it with WriteProcessMemory and reads it back
 * with ReadProcessMemory after the worker thread exits. */
#define REFLOW_JSON_CAP 65536 /* struct total: 65640 bytes */
typedef struct {
    uint32_t op;
    uint32_t value; /* OP_SET_VISIBLE: 0/1 */
    uint64_t hwnd;
    int32_t status;   /* RES_* */
    int32_t valid;    /* OP_MAINTAIN: loader still owned+matched */
    uint64_t loader_ptr;
    int32_t loader_visible;
    int32_t enforcement_count;
    int32_t maintenance_count;
    double main_w;
    double main_h;
    double content_h;
    double loader_w;
    double loader_h;
    int32_t node_count;
    int32_t incomplete;
    uint32_t json_len;
    char json[REFLOW_JSON_CAP];
} ReflowBlock;

#endif



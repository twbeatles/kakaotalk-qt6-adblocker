/* Production dispatcher + validation with a synthetic Qt tree. No injection. */
#include "payload.c"
#include "validate.c"

static int visible = 1, writes = 0, fail_after_hide = 0;
static uint64_t current_loader = 0x1300;

int qt_init(const wchar_t *dir) { (void)dir; return 0; }
HWND qt_discover_main(void) { return (HWND)(uintptr_t)1; }
const char *qt_walk_diag(void) { return "fixture"; }
const char *qt_infra_diag(void) { return "fixture"; }
int qt_run_on_gui(HWND hwnd, qt_work_fn work, void *ctx) {
    (void)hwnd;
    return work(ctx);
}
static int deep_mode = 0;

int qt_walk(ReflowNode *nodes, int *count, int *incomplete) {
    if (deep_mode) {
        /* 24-deep chain, 60-char class names, incomplete walk: exercises
         * describe_deepest's bound (N-001 regression). The old accounting
         * walked `at` out of the 512-byte buffer here. */
        for (int i = 0; i < 24; i++) {
            memset(&nodes[i], 0, sizeof(nodes[i]));
            nodes[i].ptr = (uint64_t)(0x5000 + i);
            nodes[i].parent = i - 1;
            memset(nodes[i].cls, 'C', 60);
            nodes[i].cls[60] = 0;
        }
        *count = 24;
        *incomplete = 1;
        return 0;
    }
    memset(nodes, 0, 5 * sizeof(*nodes));
    canned_valid(nodes);
    nodes[3].ptr = current_loader;
    *count = 5;
    *incomplete = 0;
    return 0;
}
int qt_geometry(uint64_t ptr, double *w, double *h, int *v) {
    *w = 400;
    *h = ptr == 0x1000 ? 700 : ptr == 0x1100 ? (visible ? 580 : 700) : 120;
    *v = ptr == current_loader ? visible : 1;
    if (fail_after_hide && !visible)
        return -1;
    return 0;
}
void qt_set_visible(uint64_t ptr, int value) {
    if (ptr == current_loader) {
        visible = value;
        writes++;
    }
}
int qt_maintain_owned(uint64_t ptr, int *rehidden) {
    *rehidden = 0;
    return ptr == current_loader;
}

int main(void) {
    ReflowBlock block;
    memset(&block, 0, sizeof(block));
    block.op = OP_APPLY;
    if (ReflowOp(&block) != RES_OK || visible || writes != 1 || block.loader_ptr != current_loader)
        return 1;
    block.op = OP_RESTORE;
    block.value = 1;
    if (ReflowOp(&block) != RES_OK || !visible || writes != 2)
        return 2;
    memset(&block, 0, sizeof(block));
    block.op = OP_APPLY;
    fail_after_hide = 1;
    if (ReflowOp(&block) != RES_FENCE || block.loader_ptr != current_loader || visible)
        return 3;
    fail_after_hide = 0;
    block.op = OP_RESTORE;
    block.value = 1;
    if (ReflowOp(&block) != RES_OK || !visible)
        return 4;
    current_loader = 0x2300;
    {
        int before = writes;
        if (ReflowOp(&block) != RES_STALE || writes != before)
            return 5;
    }
    visible = 0;
    memset(&block, 0, sizeof(block));
    block.op = OP_APPLY;
    {
        int before = writes;
        if (ReflowOp(&block) != RES_NOT_VISIBLE || writes != before || block.loader_ptr != 0)
            return 6;
    }
    deep_mode = 1;
    memset(&block, 0, sizeof(block));
    block.op = OP_INSPECT;
    if (ReflowOp(&block) != RES_INCOMPLETE)
        return 7;
    if (strstr(block.json, "incomplete") == NULL)
        return 7;
    deep_mode = 0;
    puts("{\"payload_selftest\":\"ok\"}");
    return 0;
}

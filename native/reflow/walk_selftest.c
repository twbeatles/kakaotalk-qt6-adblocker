/* Exercise the production Qt reader/walker with an ABI-shaped fake tree.
 * No Qt installation or target process is needed. Empty leaf QList values
 * must end a branch successfully; malformed nonempty values must fence it. */
#include "qtlive.c"

static int malformed;
static void *root_vtable[1];
static void **root_object = root_vtable;
static void *window_items[1] = { &root_object };

static void list_value(void *out, void *data, int64_t size) {
    memset(out, 0, 24);
    memcpy((char *)out + 8, &data, 8);
    memcpy((char *)out + 16, &size, 8);
}
static void windows_value(void *out) { list_value(out, window_items, 1); }
static void title_value(void *wnd, void *out) {
    (void)wnd;
    list_value(out, L"\uCE74\uCE74\uC624\uD1A1", 4);
}
static void *content_value(void *wnd) { return wnd; }
/* A root with more children than the old fixed 512-slot buffer held. */
#define WIDE_KIDS 600
static int wide;
static void **wide_objects[WIDE_KIDS];
static void *wide_items[WIDE_KIDS];

static void children_value(void *obj, void *out) {
    if (wide && obj == (void *)&root_object) {
        list_value(out, wide_items, WIDE_KIDS);
        return;
    }
    list_value(out, NULL, malformed ? 1 : 0);
}
static void clear_value(void *str) { (void)str; }
static void *context_value(const void *obj) { (void)obj; return NULL; }
static void *meta_value(void *obj) { return obj; }
static const char *class_value(void *meta) { (void)meta; return "QQuickItem"; }

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "walk self-test failed at line %d\n", __LINE__); return 1; \
} } while (0)

int main(void) {
    unsigned char value[24];
    void *items[2] = { NULL, NULL };
    void *data[2] = { &root_object, &malformed };
    static ReflowNode nodes[WALK_MAX_NODES];
    int count, incomplete;

    list_value(value, NULL, 0);
    CHECK(qlist_items(value, items, 2) == 0);
    CHECK(qlist_release(value) == 0);
    list_value(value, data, 0);
    CHECK(qlist_items(value, items, 2) == 0);
    list_value(value, data, 2);
    CHECK(qlist_items(value, items, 2) == 2);
    CHECK(items[0] == data[0] && items[1] == data[1]);
    CHECK(qlist_items(value, items, 1) == -1);
    list_value(value, NULL, 1);
    CHECK(qlist_items(value, items, 2) == -1);
    list_value(value, data, -1);
    CHECK(qlist_items(value, items, 2) == -1);
    list_value(value, data, QLIST_MAX_ITEMS + 1);
    CHECK(qlist_items(value, items, 2) == -1);

    root_vtable[0] = (void *)&meta_value;
    g_ready = 1;
    g_qt.all_windows = windows_value;
    g_qt.title = title_value;
    g_qt.content_item = content_value;
    g_qt.child_items = children_value;
    g_qt.clear_qstring = clear_value;
    g_qt.context_for_object = context_value;
    g_qt.class_name = class_value;
    CHECK(qt_walk(nodes, &count, &incomplete) == RES_OK);
    CHECK(count == 1 && incomplete == 0 && nodes[0].parent == -1);
    CHECK(strcmp(nodes[0].cls, "QQuickItem") == 0);
    /* Wide fan-out: every child is walked, nothing is fenced. */
    for (int i = 0; i < WIDE_KIDS; i++) {
        wide_objects[i] = root_vtable;
        wide_items[i] = &wide_objects[i];
    }
    wide = 1;
    CHECK(qt_walk(nodes, &count, &incomplete) == RES_OK);
    CHECK(count == WIDE_KIDS + 1 && incomplete == 0);
    CHECK(nodes[1].parent == 0 && nodes[WIDE_KIDS].parent == 0);
    wide = 0;
    malformed = 1;
    CHECK(qt_walk(nodes, &count, &incomplete) == RES_FENCE);
    CHECK(strcmp(qt_walk_diag(), "walk:children") == 0);
    puts("{\"walk_selftest\":\"ok\"}");
    return 0;
}

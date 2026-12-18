#include "validate.h"

#include <math.h>
#include <string.h>

static int starts_with(const char *s, const char *prefix) {
    return strncmp(s, prefix, strlen(prefix)) == 0;
}

static int find_id(const ReflowReport *r, const char *id) {
    int found = -1, count = 0;
    for (int i = 0; i < r->count; i++) {
        if (strcmp(r->nodes[i].id, id) == 0) {
            found = i;
            count++;
        }
    }
    return count == 1 ? found : -1;
}

int reflow_find_ids(const ReflowReport *r, int *main_i, int *content_i, int *loader_i,
                    int *banner_i) {
    *main_i = find_id(r, "mainWindowContent");
    *content_i = find_id(r, "content");
    *loader_i = find_id(r, "bannerLoader");
    *banner_i = find_id(r, "banner");
    if (*main_i < 0 || *content_i < 0 || *loader_i < 0 || *banner_i < 0)
        return RES_AMBIGUOUS;
    return RES_OK;
}

int reflow_validate(const ReflowReport *report, ReflowCandidate *cand, const char **detail) {
#define DENY_FENCE(name)                                                                     \
    do {                                                                                     \
        if (detail != NULL)                                                                  \
            *detail = name;                                                                  \
        return RES_FENCE;                                                                    \
    } while (0)
    if (report == NULL || report->nodes == NULL)
        DENY_FENCE("null-report");
    if (report->incomplete)
        return RES_INCOMPLETE;
    int main_i, content_i, loader_i, banner_i;
    if (reflow_find_ids(report, &main_i, &content_i, &loader_i, &banner_i) != RES_OK) {
        /* No main content at all (lock/login screen, content mid-rebuild)
         * differs from a duplicated candidate: the host waits instead of
         * spending its failure budget. Still a refusal, never a write. */
        int any_main = 0;
        for (int i = 0; i < report->count; i++)
            if (strcmp(report->nodes[i].id, "mainWindowContent") == 0)
                any_main = 1;
        if (!any_main && detail != NULL)
            *detail = "no-main-content";
        return RES_AMBIGUOUS;
    }
    const ReflowNode *main = &report->nodes[main_i];
    const ReflowNode *content = &report->nodes[content_i];
    const ReflowNode *loader = &report->nodes[loader_i];
    const ReflowNode *banner = &report->nodes[banner_i];
    if (!starts_with(main->cls, "MainWindowContent_QMLTYPE_"))
        DENY_FENCE("main-class");
    if (!starts_with(content->cls, "StackView_QMLTYPE_"))
        DENY_FENCE("content-class");
    if (strcmp(loader->cls, "QQuickLoader") != 0)
        DENY_FENCE("loader-class");
    if (!starts_with(banner->cls, "AdBanner_QMLTYPE_"))
        DENY_FENCE("banner-class");
    /* The loader's parent must be a QQuickColumnLayout under main.
     * (Pointer-unique nodes make "exactly one" equivalent to this check;
     * out-of-range parent indices fail closed.) */
    if (loader->parent < 0 || loader->parent >= report->count)
        DENY_FENCE("column-range");
    {
        const ReflowNode *column = &report->nodes[loader->parent];
        if (strcmp(column->cls, "QQuickColumnLayout") != 0)
            DENY_FENCE("column-class");
        if (column->parent != main_i)
            DENY_FENCE("column-under-main");
    }
    if (loader->parent != content->parent)
        DENY_FENCE("sibling");
    if (banner->parent != loader_i)
        DENY_FENCE("banner-under-loader");
    /* The banner creative has a fixed width (live: 500px) and does not
     * stretch when the window grows wider (live: 500px loader in a 592px
     * main). Accept a narrower loader; deny only a loader wider than the
     * main content (structural overflow). Other fences (classes, parent
     * chain, sibling, banner-under-loader, height) still pin identity. */
    if (loader->width - main->width > WIDTH_TOLERANCE)
        DENY_FENCE("width");
    if (loader->height < LOADER_MIN_HEIGHT || loader->height > LOADER_MAX_HEIGHT)
        DENY_FENCE("height");
    cand->main_idx = main_i;
    cand->content_idx = content_i;
    cand->loader_idx = loader_i;
    cand->banner_idx = banner_i;
    return RES_OK;
}

/* Canned valid report mirroring a verified live structure. Geometry and
 * classes satisfy every fence; the gate tests below mutate copies. */
static void canned_valid(ReflowNode *n) {
    /* 0 main */
    n[0].ptr = 0x1000;
    n[0].parent = -1;
    strcpy(n[0].id, "mainWindowContent");
    strcpy(n[0].cls, "MainWindowContent_QMLTYPE_7");
    n[0].width = 400;
    n[0].height = 700;
    n[0].visible = 1;
    /* 1 content (sibling of the loader under the column) */
    n[1].ptr = 0x1100;
    n[1].parent = 2;
    strcpy(n[1].id, "content");
    strcpy(n[1].cls, "StackView_QMLTYPE_12");
    n[1].width = 400;
    n[1].height = 700;
    n[1].visible = 1;
    /* 2 column (child of main, parent of loader) */
    n[2].ptr = 0x1200;
    n[2].parent = 0;
    strcpy(n[2].id, "");
    strcpy(n[2].cls, "QQuickColumnLayout");
    n[2].width = 400;
    n[2].height = 700;
    n[2].visible = 1;
    /* 3 loader (child of column) */
    n[3].ptr = 0x1300;
    n[3].parent = 2;
    strcpy(n[3].id, "bannerLoader");
    strcpy(n[3].cls, "QQuickLoader");
    n[3].width = 400;
    n[3].height = 120;
    n[3].visible = 1;
    /* 4 banner (child of loader) */
    n[4].ptr = 0x1400;
    n[4].parent = 3;
    strcpy(n[4].id, "banner");
    strcpy(n[4].cls, "AdBanner_QMLTYPE_3");
    n[4].width = 400;
    n[4].height = 120;
    n[4].visible = 1;
}

int reflow_test_gates(void) {
    ReflowNode nodes[6];
    ReflowReport report;
    ReflowCandidate cand;
    report.nodes = nodes;
    report.count = 5;
    report.incomplete = 0;
    canned_valid(nodes);
    if (reflow_validate(&report, &cand, NULL) != RES_OK)
        return 1;
    /* incomplete */
    report.incomplete = 1;
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 2;
    report.incomplete = 0;
    /* foreign_class */
    strcpy(nodes[3].cls, "QQuickRectangle");
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 3;
    strcpy(nodes[3].cls, "QQuickLoader");
    /* foreign_parent */
    nodes[3].parent = 99;
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 4;
    nodes[3].parent = 2;
    /* ambiguous_loader: duplicate bannerLoader id */
    nodes[5].ptr = 0x1500;
    nodes[5].parent = 2;
    strcpy(nodes[5].id, "bannerLoader");
    strcpy(nodes[5].cls, "QQuickLoader");
    nodes[5].width = 400;
    nodes[5].height = 120;
    nodes[5].visible = 1;
    report.count = 6;
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 5;
    report.count = 5;
    /* missing_banner */
    strcpy(nodes[4].id, "gone");
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 6;
    /* narrower-loader: fixed creative in a wider window (live 500-in-592).
     * Structural identity holds, so it must be accepted. */
    canned_valid(nodes);
    report.count = 5;
    report.incomplete = 0;
    nodes[3].width = 300;
    if (reflow_validate(&report, &cand, NULL) != RES_OK)
        return 7;
    /* wider-loader: banner slot must never overflow the main content. */
    canned_valid(nodes);
    report.count = 5;
    report.incomplete = 0;
    nodes[3].width = 500;
    if (reflow_validate(&report, &cand, NULL) == RES_OK)
        return 8;
    /* no-main-content (lock/login screen) is a distinct refusal, while a
     * duplicate candidate keeps the generic ambiguity detail. */
    {
        const char *detail = "";
        canned_valid(nodes);
        report.count = 5;
        report.incomplete = 0;
        strcpy(nodes[0].id, "lockModeView");
        if (reflow_validate(&report, &cand, &detail) != RES_AMBIGUOUS
            || strcmp(detail, "no-main-content") != 0)
            return 9;
        canned_valid(nodes);
        nodes[5] = nodes[3];
        nodes[5].ptr = 0x1500;
        report.count = 6;
        detail = "";
        if (reflow_validate(&report, &cand, &detail) != RES_AMBIGUOUS || strcmp(detail, "") != 0)
            return 10;
        report.count = 5;
    }
    return 0;
}

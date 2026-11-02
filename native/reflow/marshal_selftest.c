/* GUI-marshal lifetime self-test (no target process needed).
 *
 * Drives qt_run_on_gui against a window owned by a local GUI thread and
 * checks the timeout contract the payload relies on:
 *   1. idle GUI thread: work runs and its status is returned;
 *   2. GUI thread busy past the send timeout: RES_MARSHAL_TIMEOUT and the
 *      work never runs, even after the thread starts pumping again;
 *   3. work outliving the send timeout: the caller does not return until
 *      the work finished writing into ctx (no use-after-free window);
 *   4. a concurrent second caller is refused without touching the first.
 * Exit code 0 on success, the failing case number otherwise. */
#include <stdio.h>
#include <windows.h>

#include "qtlive.h"

typedef struct {
    DWORD busy_ms;
    HWND hwnd;
    HANDLE ready;
} GuiThread;

typedef struct {
    DWORD sleep_ms;
    volatile LONG runs;
    volatile LONG finished;
} WorkCtx;

static LRESULT CALLBACK plain_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static DWORD WINAPI gui_main(LPVOID param) {
    GuiThread *g = (GuiThread *)param;
    MSG msg;
    g->hwnd = CreateWindowExW(0, L"MarshalSelfTest", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL,
                              GetModuleHandleW(NULL), NULL);
    SetEvent(g->ready);
    if (g->busy_ms != 0)
        Sleep(g->busy_ms);
    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    DestroyWindow(g->hwnd);
    return 0;
}

static HANDLE start_gui(GuiThread *g, DWORD busy_ms, DWORD *tid) {
    HANDLE thread;
    g->busy_ms = busy_ms;
    g->hwnd = NULL;
    g->ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    thread = CreateThread(NULL, 0, gui_main, g, 0, tid);
    WaitForSingleObject(g->ready, INFINITE);
    CloseHandle(g->ready);
    return thread;
}

static void stop_gui(HANDLE thread, DWORD tid) {
    PostThreadMessageW(tid, WM_QUIT, 0, 0);
    WaitForSingleObject(thread, 30000);
    CloseHandle(thread);
}

static int work(void *ctx) {
    WorkCtx *w = (WorkCtx *)ctx;
    InterlockedIncrement(&w->runs);
    if (w->sleep_ms != 0)
        Sleep(w->sleep_ms);
    InterlockedExchange(&w->finished, 1);
    return 42;
}

typedef struct {
    HWND hwnd;
    WorkCtx *ctx;
    volatile int rc;
} Caller;

static DWORD WINAPI call_from_thread(LPVOID param) {
    Caller *c = (Caller *)param;
    c->rc = qt_run_on_gui(c->hwnd, work, c->ctx);
    return 0;
}

int main(void) {
    WNDCLASSW wc;
    GuiThread g;
    HANDLE thread;
    DWORD tid, t0, elapsed;
    WorkCtx w;
    int rc;

    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc = plain_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"MarshalSelfTest";
    RegisterClassW(&wc);

    /* 1. idle GUI thread. */
    thread = start_gui(&g, 0, &tid);
    memset(&w, 0, sizeof(w));
    rc = qt_run_on_gui(g.hwnd, work, &w);
    stop_gui(thread, tid);
    if (rc != 42 || w.runs != 1 || !w.finished) {
        fprintf(stderr, "case 1: rc=%d runs=%ld\n", rc, w.runs);
        return 1;
    }

    /* 2. GUI thread busy past the 5s send timeout. */
    thread = start_gui(&g, 6500, &tid);
    memset(&w, 0, sizeof(w));
    rc = qt_run_on_gui(g.hwnd, work, &w);
    if (rc != RES_MARSHAL_TIMEOUT) {
        fprintf(stderr, "case 2: rc=%d (want marshal timeout)\n", rc);
        stop_gui(thread, tid);
        return 2;
    }
    Sleep(2500); /* the GUI thread is pumping again by now */
    stop_gui(thread, tid);
    if (w.runs != 0) {
        fprintf(stderr, "case 2: abandoned work ran %ld time(s)\n", w.runs);
        return 2;
    }

    /* 3. work outliving the send timeout. */
    thread = start_gui(&g, 0, &tid);
    memset(&w, 0, sizeof(w));
    w.sleep_ms = 6500;
    t0 = GetTickCount();
    rc = qt_run_on_gui(g.hwnd, work, &w);
    elapsed = GetTickCount() - t0;
    stop_gui(thread, tid);
    if (!w.finished || rc != 42 || elapsed < 6000) {
        fprintf(stderr, "case 3: rc=%d finished=%ld elapsed=%lu\n", rc, w.finished,
                (unsigned long)elapsed);
        return 3;
    }

    /* 4. a second caller while the first call's work still runs is refused
     *    at once, never runs, and leaves the first call's result intact. */
    {
        Caller first;
        WorkCtx w2;
        HANDLE caller;
        thread = start_gui(&g, 0, &tid);
        memset(&w, 0, sizeof(w));
        memset(&w2, 0, sizeof(w2));
        w.sleep_ms = 2000;
        first.hwnd = g.hwnd;
        first.ctx = &w;
        first.rc = -1;
        caller = CreateThread(NULL, 0, call_from_thread, &first, 0, NULL);
        while (w.runs == 0)
            Sleep(5);
        t0 = GetTickCount();
        rc = qt_run_on_gui(g.hwnd, work, &w2);
        elapsed = GetTickCount() - t0;
        WaitForSingleObject(caller, INFINITE);
        CloseHandle(caller);
        if (rc != RES_FENCE || w2.runs != 0 || elapsed > 1000 || first.rc != 42) {
            stop_gui(thread, tid);
            fprintf(stderr, "case 4: rc=%d runs=%ld elapsed=%lu first=%d\n", rc, w2.runs,
                    (unsigned long)elapsed, first.rc);
            return 4;
        }
        /* The slot is free again once the first call returned. */
        memset(&w2, 0, sizeof(w2));
        rc = qt_run_on_gui(g.hwnd, work, &w2);
        stop_gui(thread, tid);
        if (rc != 42 || w2.runs != 1) {
            fprintf(stderr, "case 4: follow-up rc=%d runs=%ld\n", rc, w2.runs);
            return 4;
        }
    }

    printf("{\"marshal_selftest\":\"ok\"}\n");
    return 0;
}

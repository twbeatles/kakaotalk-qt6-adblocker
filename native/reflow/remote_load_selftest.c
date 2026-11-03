/* Real Windows threads and allocations; never touches another application. */
#define wmain reflow_cli_main
#include "injector.c"
#undef wmain

static HANDLE gate;
static DWORD WINAPI delayed_reader(void *arg) {
    WaitForSingleObject(gate, INFINITE);
    return wcscmp((const wchar_t *)arg, L"fixture.dll") == 0 ? 1 : 0;
}

int main(void) {
    HANDLE process = GetCurrentProcess(), thread, observer;
    DWORD code;
    MEMORY_BASIC_INFORMATION info;
    /* Timeout diagnostic is expected; PowerShell 5 treats stderr as an error. */
    (void)freopen("NUL", "w", stderr);
    wchar_t *path = VirtualAllocEx(process, NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (path == NULL)
        return 1;
    wcscpy(path, L"fixture.dll");
    gate = CreateEventW(NULL, TRUE, FALSE, NULL);
    thread = CreateThread(NULL, 0, delayed_reader, path, 0, NULL);
    if (gate == NULL || thread == NULL
        || !DuplicateHandle(process, thread, process, &observer, 0, FALSE, DUPLICATE_SAME_ACCESS))
        return 2;
    if (finish_remote_load(process, path, thread, 0, &code) != -1)
        return 3;
    if (!VirtualQuery(path, &info, sizeof(info)) || info.State != MEM_COMMIT)
        return 4;
    SetEvent(gate);
    if (WaitForSingleObject(observer, 5000) != WAIT_OBJECT_0)
        return 5;
    GetExitCodeThread(observer, &code);
    CloseHandle(observer);
    if (code != 1)
        return 6;
    VirtualFreeEx(process, path, 0, MEM_RELEASE);
    path = VirtualAllocEx(process, NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (path == NULL)
        return 7;
    wcscpy(path, L"fixture.dll");
    thread = CreateThread(NULL, 0, delayed_reader, path, 0, NULL);
    if (thread == NULL || finish_remote_load(process, path, thread, 5000, &code) != 0)
        return 8;
    if (!VirtualQuery(path, &info, sizeof(info)) || info.State != MEM_FREE)
        return 9;
    CloseHandle(gate);
    puts("{\"remote_load_selftest\":\"ok\"}");
    return 0;
}

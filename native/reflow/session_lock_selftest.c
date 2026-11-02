/* Test the production target lock without injecting into any process. */
#define wmain reflow_cli_main
#include "injector.c"
#undef wmain

static DWORD WINAPI probe_lock(void *arg) {
    HANDLE lock = acquire_target_lock(*(DWORD *)arg);
    if (lock == NULL)
        return 0;
    ReleaseMutex(lock);
    CloseHandle(lock);
    return 1;
}

static int acquired_on_other_thread(DWORD pid) {
    HANDLE thread = CreateThread(NULL, 0, probe_lock, &pid, 0, NULL);
    DWORD result = 2;
    if (thread == NULL)
        return -1;
    WaitForSingleObject(thread, INFINITE);
    GetExitCodeThread(thread, &result);
    CloseHandle(thread);
    return (int)result;
}

int main(void) {
    DWORD pid = GetCurrentProcessId();
    HANDLE lock = acquire_target_lock(pid);
    if (lock == NULL)
        return 1;
    if (acquired_on_other_thread(pid) != 0)
        return 2;
    if (acquired_on_other_thread(pid + 1) != 1)
        return 3;
    ReleaseMutex(lock);
    CloseHandle(lock);
    if (acquired_on_other_thread(pid) != 1)
        return 4;
    puts("{\"session_lock_selftest\":\"ok\"}");
    return 0;
}

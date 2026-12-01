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

static int write_stop_bytes(const wchar_t *dir, const char *text) {
    wchar_t path[32768];
    HANDLE f;
    DWORD written = 0, n = (DWORD)strlen(text);
    join_path_a(path, 32767, dir, REFLOW_STOP_FILE);
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    if (n > 0 && (!WriteFile(f, text, n, &written, NULL) || written != n)) {
        CloseHandle(f);
        return -1;
    }
    CloseHandle(f);
    return 0;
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
    /* Stop file is session-scoped: the owning session and the legacy
     * broadcast detach; another session's request is ignored. */
    {
        wchar_t base[32768], dir[32768], stop[32768];
        DWORD n = GetTempPathW(32767, base);
        if (n == 0 || n >= 32767)
            return 5;
        _snwprintf(dir, 32767, L"%sqt6adb-stop-scope-%lu", base, (unsigned long)pid);
        dir[32767] = 0;
        RemoveDirectoryW(dir);
        if (!CreateDirectoryW(dir, NULL))
            return 5;
        if (stop_for_session(dir, "s-1") != 0)
            return 5;
        if (write_stop_bytes(dir, "s-1") != 0)
            return 5;
        if (stop_for_session(dir, "s-1") != 1)
            return 5;
        if (write_stop_bytes(dir, "s-2") != 0)
            return 6;
        if (stop_for_session(dir, "s-1") != 0)
            return 6;
        if (write_stop_bytes(dir, "restore-and-detach") != 0)
            return 7;
        if (stop_for_session(dir, "s-1") != 1)
            return 7;
        if (write_stop_bytes(dir, "s-1\n") != 0)
            return 7;
        if (stop_for_session(dir, "s-1") != 1)
            return 7;
        join_path_a(stop, 32767, dir, REFLOW_STOP_FILE);
        DeleteFileW(stop);
        RemoveDirectoryW(dir);
    }
    puts("{\"session_lock_selftest\":\"ok\"}");
    return 0;
}

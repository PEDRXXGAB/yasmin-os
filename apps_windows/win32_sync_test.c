#include <windows.h>

static HANDLE g_out;
static CRITICAL_SECTION g_cs;
static volatile LONG g_counter = 0;
static DWORD g_tls_idx = TLS_OUT_OF_INDEXES;
static volatile DWORD g_worker_err_seen = 0;
static volatile ULONG_PTR g_worker_tls_initial = 0xDEAD;
static volatile ULONG_PTR g_worker_tls_after = 0;

static void win_print(const char *s) {
    DWORD n = 0;
    while (s[n]) n++;
    DWORD w = 0;
    WriteFile(g_out, s, n, &w, NULL);
}

static void win_fail(const char *msg, DWORD code) {
    win_print("[FAIL] ");
    win_print(msg);
    win_print("\n");
    ExitProcess(code);
}

static DWORD WINAPI worker_err_tls_sleep(LPVOID param) {
    (void)param;
    SetLastError(0x5678);
    g_worker_err_seen = GetLastError();

    g_worker_tls_initial = (ULONG_PTR)TlsGetValue(g_tls_idx);
    TlsSetValue(g_tls_idx, (LPVOID)0xBBBB);
    g_worker_tls_after = (ULONG_PTR)TlsGetValue(g_tls_idx);

    Sleep(150);
    return 77;
}

static DWORD WINAPI worker_cs(LPVOID param) {
    (void)param;
    for (int i = 0; i < 200; i++) {
        EnterCriticalSection(&g_cs);
        LONG v = g_counter;
        g_counter = v + 1;
        LeaveCriticalSection(&g_cs);
    }
    return 0;
}

void mainCRTStartup(void) {
    g_out = GetStdHandle(STD_OUTPUT_HANDLE);
    win_print("=== win32_sync_test (PE32+ x64) ===\n");

    // 1. LastError + TLS + WaitForSingleObject
    g_tls_idx = TlsAlloc();
    if (g_tls_idx == TLS_OUT_OF_INDEXES) win_fail("TlsAlloc", 10);

    SetLastError(42);
    if (TlsGetValue(g_tls_idx) != NULL || GetLastError() != 0)
        win_fail("TlsGetValue clear LastError", 11);

    if (!TlsSetValue(g_tls_idx, (LPVOID)0xAAAA)) win_fail("TlsSetValue main", 12);
    SetLastError(0x1234);

    if (WaitForSingleObject((HANDLE)0xDEAD, 0) != WAIT_FAILED || GetLastError() != ERROR_INVALID_HANDLE)
        win_fail("WaitForSingleObject invalid handle", 13);

    SetLastError(0x1234);
    DWORD tid = 0;
    HANDLE th = CreateThread(NULL, 0, worker_err_tls_sleep, NULL, 0, &tid);
    if (!th) win_fail("CreateThread worker1", 14);

    if (WaitForSingleObject(th, 0) != WAIT_TIMEOUT) win_fail("WaitForSingleObject(0)", 15);
    if (WaitForSingleObject(th, 30) != WAIT_TIMEOUT) win_fail("WaitForSingleObject(30)", 16);
    if (WaitForSingleObject(th, INFINITE) != WAIT_OBJECT_0) win_fail("WaitForSingleObject(INF)", 17);
    if (WaitForSingleObject(th, 0) != WAIT_OBJECT_0) win_fail("WaitForSingleObject exited", 18);

    if (GetLastError() != 0x1234) win_fail("Main LastError preserved", 19);
    if (g_worker_err_seen != 0x5678) win_fail("Worker LastError isolated", 20);
    if (g_worker_tls_initial != 0 || g_worker_tls_after != 0xBBBB) win_fail("Worker TLS isolated", 21);
    if ((ULONG_PTR)TlsGetValue(g_tls_idx) != 0xAAAA) win_fail("Main TLS preserved", 22);

    if (!CloseHandle(th)) win_fail("CloseHandle valid", 23);
    if (CloseHandle(th) || GetLastError() != ERROR_INVALID_HANDLE) win_fail("CloseHandle double", 24);

    // Invalid TLS index + free/reuse
    TlsGetValue(99);
    if (GetLastError() != ERROR_INVALID_PARAMETER) win_fail("TlsGetValue invalid idx", 25);
    if (!TlsFree(g_tls_idx)) win_fail("TlsFree", 26);
    DWORD reused = TlsAlloc();
    if (reused != g_tls_idx || TlsGetValue(reused) != NULL || GetLastError() != 0)
        win_fail("TlsAlloc reuse cleared", 27);
    TlsFree(reused);
    win_print("[PASS] LastError + TLS + WaitForSingleObject\n");

    // 2. CriticalSection (recursao + 2 threads)
    InitializeCriticalSection(&g_cs);
    EnterCriticalSection(&g_cs);
    EnterCriticalSection(&g_cs);
    LeaveCriticalSection(&g_cs);
    LeaveCriticalSection(&g_cs);

    HANDLE th2 = CreateThread(NULL, 0, worker_cs, NULL, 0, &tid);
    if (!th2) win_fail("CreateThread worker_cs", 30);
    for (int i = 0; i < 200; i++) {
        EnterCriticalSection(&g_cs);
        LONG v = g_counter;
        g_counter = v + 1;
        LeaveCriticalSection(&g_cs);
    }
    if (WaitForSingleObject(th2, INFINITE) != WAIT_OBJECT_0) win_fail("Wait worker_cs", 31);
    CloseHandle(th2);
    DeleteCriticalSection(&g_cs);
    if (g_counter != 400) win_fail("CriticalSection counter != 400", 32);
    win_print("[PASS] CriticalSection (recursive + 2 threads = 400)\n");

    // 3. VirtualProtect (sucesso + falha sem alteracao parcial)
    LPVOID p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!p) win_fail("VirtualAlloc", 40);
    DWORD old = 0;
    if (!VirtualProtect(p, 4096, PAGE_READONLY, &old)) win_fail("VirtualProtect RO", 41);
    if (!VirtualProtect(p, 4096, PAGE_READWRITE, &old) || old != PAGE_READONLY)
        win_fail("VirtualProtect RW old!=RO", 42);
    if (VirtualProtect(p, 65536, PAGE_READONLY, &old) || GetLastError() != ERROR_INVALID_ADDRESS)
        win_fail("VirtualProtect bad range", 43);
    if (!VirtualProtect(p, 4096, PAGE_READWRITE, &old) || old != PAGE_READWRITE)
        win_fail("VirtualProtect atomic no partial", 44);
    if (VirtualProtect(p, 4096, PAGE_NOACCESS, &old) || GetLastError() != ERROR_INVALID_PARAMETER)
        win_fail("VirtualProtect unsupported PAGE_NOACCESS", 45);
    win_print("[PASS] VirtualProtect (atomic + old protect + errors)\n");

    win_print("=== ALL WIN32 TESTS PASSED ===\n");
    ExitProcess(0);
}

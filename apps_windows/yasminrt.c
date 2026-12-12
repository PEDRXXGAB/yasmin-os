#include <windows.h>

static int dll_attached = 0;

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        dll_attached = 1;
    }
    return TRUE;
}

__declspec(dllexport) const char *yasmin_versao(void) {
    return dll_attached
        ? "YASMINRT.DLL v1.4 (DllMain OK + Relocada em C:\\WINDOWS\\SYSTEM32)"
        : "YASMINRT.DLL v1.4 (Sem DllMain)";
}

__declspec(dllexport) long long yasmin_fatorial(int n) {
    long long r = 1;
    for (int i = 2; i <= n; i++) r *= i;
    return r;
}

__declspec(dllexport) void yasmin_log(const char *msg) {
    HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD len = 0;
    while (msg[len]) len++;
    DWORD written = 0;
    WriteFile(hOut, "[YASMINRT.DLL] ", 15, &written, NULL);
    WriteFile(hOut, msg, len, &written, NULL);
    WriteFile(hOut, "\n", 1, &written, NULL);
}

#include <windows.h>

static void win_print(HANDLE h, const char *s) {
    DWORD len = 0;
    while (s[len]) len++;
    DWORD written = 0;
    WriteFile(h, s, len, &written, NULL);
}

static void win_print_u64(HANDLE h, unsigned long long v) {
    char buf[24];
    int i = 0;
    if (v == 0) { win_print(h, "0"); return; }
    while (v > 0) { buf[i++] = (char)('0' + (v % 10)); v /= 10; }
    for (int l = 0, r = i - 1; l < r; l++, r--) { char t = buf[l]; buf[l] = buf[r]; buf[r] = t; }
    DWORD written = 0;
    WriteFile(h, buf, (DWORD)i, &written, NULL);
}

void mainCRTStartup(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    char pc_name[32];
    DWORD sz = sizeof(pc_name);
    GetComputerNameA(pc_name, &sz);

    DWORD pid = GetCurrentProcessId();
    ULONGLONG ms = GetTickCount64();

    win_print(out, "Ola do Windows 64-bit (.EXE) rodando em RING 3!\n\n");
    win_print(out, "API Win32 chamada: KERNEL32.dll (IAT real!)\n");
    win_print(out, "Computador (GetComputerNameA): "); win_print(out, pc_name); win_print(out, "\n");
    win_print(out, "PID (GetCurrentProcessId): "); win_print_u64(out, pid); win_print(out, "\n");
    win_print(out, "Uptime (GetTickCount64): "); win_print_u64(out, ms); win_print(out, " ms\n\n");
    win_print(out, "Sem kernel Windows NT! Executado pelo Yasmin OS!\n");

    ExitProcess(0);
}

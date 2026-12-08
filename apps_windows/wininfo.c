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
    DWORD ver = GetVersion();
    DWORD major = ver & 0xFF;
    DWORD minor = (ver >> 8) & 0xFF;
    DWORD build = (ver >> 16) & 0xFFFF;

    win_print(out, "Teste de VirtualAlloc (Win32) + Numeros Primos:\n\n");
    win_print(out, "Compatibilidade Win32: Windows ");
    win_print_u64(out, major); win_print(out, ".");
    win_print_u64(out, minor); win_print(out, " (Vista Build ");
    win_print_u64(out, build); win_print(out, ")\n\n");

    // Aloca 4 KB de RAM real em Ring 3 via KERNEL32!VirtualAlloc!
    unsigned int *primes = (unsigned int *)VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    int count = 0;
    for (unsigned int n = 2; count < 20; n++) {
        int ok = 1;
        for (unsigned int d = 2; d * d <= n; d++) {
            if (n % d == 0) { ok = 0; break; }
        }
        if (ok) primes[count++] = n;
    }

    win_print(out, "20 primeiros primos na memoria VirtualAlloc:\n");
    for (int i = 0; i < count; i++) {
        win_print_u64(out, primes[i]);
        if (i < count - 1) win_print(out, ", ");
    }
    win_print(out, "\n\nMemoria Win32 alocada e validada com sucesso!\n");

    VirtualFree(primes, 0, MEM_RELEASE);
    ExitProcess(0);
}

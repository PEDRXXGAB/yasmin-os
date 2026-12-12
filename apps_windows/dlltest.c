#include <windows.h>

__declspec(dllimport) const char *yasmin_versao(void);
__declspec(dllimport) long long yasmin_fatorial(int n);
__declspec(dllimport) void yasmin_log(const char *msg);

static void i64_to_str(long long v, char *out) {
    char tmp[24];
    int i = 0, p = 0;
    if (v == 0) { out[0] = '0'; out[1] = 0; return; }
    while (v > 0 && i < 20) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
}

void mainCRTStartup(void) {
    yasmin_log("Chamada dinamica via Export Table + Relocacoes PE32+!");
    yasmin_log(yasmin_versao());

    char buf[48] = "Fatorial(10) calculado pela DLL = ";
    int p = 0;
    while (buf[p]) p++;
    i64_to_str(yasmin_fatorial(10), buf + p);
    yasmin_log(buf);

    ExitProcess(0);
}

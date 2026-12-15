#include <stdint.h>

static inline long sys3(long n, long a1, long a2, long a3) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return r;
}

void _start(void) {
    const char *msg = "[DYNTEST.ELF] Executado com sucesso apos PT_INTERP (/LINUX/YLD.SO)!\n";
    long len = 0;
    while (msg[len]) len++;
    sys3(1, 1, (long)msg, len);
    sys3(60, 0, 0, 0);
}

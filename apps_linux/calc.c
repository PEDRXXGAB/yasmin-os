#include <stdint.h>

static inline long sys1(long n, long a1) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
    return ret;
}

static inline long sys3(long n, long a1, long a2, long a3) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return ret;
}

static void print(const char *s) {
    long n = 0; while (s[n]) n++;
    sys3(1, 1, (long)s, n);
}

static void print_u64(uint64_t v) {
    char buf[24];
    int i = 0;
    if (v == 0) { print("0"); return; }
    while (v > 0) { buf[i++] = '0' + (v % 10); v /= 10; }
    for (int l = 0, r = i - 1; l < r; l++, r--) { char t = buf[l]; buf[l] = buf[r]; buf[r] = t; }
    sys3(1, 1, (long)buf, i);
}

void _start(void) {
    print("Teste de Heap Linux (SYS_brk) + Fibonacci em Ring 3:\n\n");

    // Pede memoria dinamica real ao kernel via SYS_brk (syscall 12)!
    uint64_t base = (uint64_t)sys1(12, 0);
    sys1(12, (long)(base + 4096));

    uint64_t *fib = (uint64_t *)base;
    fib[0] = 0;
    fib[1] = 1;
    for (int i = 2; i < 16; i++) {
        fib[i] = fib[i - 1] + fib[i - 2];
    }

    print("Sequencia Fibonacci calculada no heap Ring 3:\n");
    for (int i = 0; i < 16; i++) {
        print_u64(fib[i]);
        if (i < 15) print(", ");
    }
    print("\n\nMemoria alocada via SYS_brk com sucesso!\n");

    sys1(231, 0);
}

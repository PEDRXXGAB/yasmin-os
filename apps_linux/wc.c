#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    mov (%rsp), %rdi\n"
    "    lea 8(%rsp), %rsi\n"
    "    andq $-16, %rsp\n"
    "    call wc_main\n"
    "    mov %rax, %rdi\n"
    "    mov $231, %rax\n"
    "    syscall\n"
);

static inline long sys1(long n, long a1) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
    return r;
}

static inline long sys3(long n, long a1, long a2, long a3) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return r;
}

static int slen(const char *s) {
    int n = 0;
    while (s[n]) n++;
    return n;
}

static void puts_s(const char *s) {
    sys3(1, 1, (long)s, slen(s));
}

static void put_u64(uint64_t v) {
    char tmp[24], out[24];
    int i = 0, p = 0;
    if (v == 0) { puts_s("0"); return; }
    while (v > 0) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
    puts_s(out);
}

int wc_main(int argc, char **argv) {
    int fd = 0;
    const char *label = "(pipe/stdin)";
    if (argc > 1 && argv[1] && argv[1][0]) {
        long opened = sys3(2, (long)argv[1], 0, 0);
        if (opened < 0) {
            puts_s("wc: erro ao abrir arquivo\n");
            return 1;
        }
        fd = (int)opened;
        label = argv[1];
    }

    uint64_t lines = 0, words = 0, bytes = 0;
    int in_word = 0;
    char buf[1024];

    for (;;) {
        long n = sys3(0, fd, (long)buf, sizeof(buf));
        if (n <= 0) break;
        bytes += (uint64_t)n;
        for (long i = 0; i < n; i++) {
            char c = buf[i];
            if (c == '\n') lines++;
            if (c == ' ' || c == '\n' || c == '\r' || c == '\t') {
                in_word = 0;
            } else if (!in_word) {
                in_word = 1;
                words++;
            }
        }
    }

    if (fd > 0) sys1(3, fd);

    puts_s("  linhas=");
    put_u64(lines);
    puts_s("  palavras=");
    put_u64(words);
    puts_s("  bytes=");
    put_u64(bytes);
    puts_s("  ");
    puts_s(label);
    puts_s("\n");
    return 0;
}

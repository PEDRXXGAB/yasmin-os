#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    mov (%rsp), %rdi\n"
    "    lea 8(%rsp), %rsi\n"
    "    andq $-16, %rsp\n"
    "    call cat_main\n"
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

static void pump_fd(int fd) {
    char buf[1024];
    for (;;) {
        long n = sys3(0, fd, (long)buf, sizeof(buf)); // SYS_read
        if (n <= 0) break;
        sys3(1, 1, (long)buf, n);                     // SYS_write(stdout)
    }
}

int cat_main(int argc, char **argv) {
    if (argc <= 1) {
        pump_fd(0); // Le do stdin / pipe!
        return 0;
    }
    for (int i = 1; i < argc; i++) {
        long fd = sys3(2, (long)argv[i], 0, 0); // SYS_open(O_RDONLY)
        if (fd < 0) {
            const char *msg = "cat: arquivo nao encontrado: ";
            sys3(1, 1, (long)msg, slen(msg));
            sys3(1, 1, (long)argv[i], slen(argv[i]));
            sys3(1, 1, (long)"\n", 1);
            return 1;
        }
        pump_fd((int)fd);
        sys1(3, fd); // SYS_close
    }
    return 0;
}

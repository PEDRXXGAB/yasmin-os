#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    mov (%rsp), %rdi\n"
    "    lea 8(%rsp), %rsi\n"
    "    andq $-16, %rsp\n"
    "    call ls_main\n"
    "    mov %rax, %rdi\n"
    "    mov $231, %rax\n"
    "    syscall\n"
);

static inline long sys1(long n, long a1) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
    return r;
}

static inline long sys2(long n, long a1, long a2) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2) : "rcx", "r11", "memory");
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

static void puts_fd(int fd, const char *s) {
    sys3(1, fd, (long)s, slen(s));
}

static void put_u64(int fd, uint64_t v) {
    char tmp[24], out[24];
    int i = 0, p = 0;
    if (v == 0) { puts_fd(fd, "0"); return; }
    while (v > 0) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
    puts_fd(fd, out);
}

int ls_main(int argc, char **argv) {
    char cwd_buf[128];
    const char *target = ".";
    if (argc > 1 && argv[1] && argv[1][0]) {
        target = argv[1];
    } else if (sys2(79, (long)cwd_buf, sizeof(cwd_buf)) > 0) {
        target = cwd_buf;
    }

    // O_RDONLY | O_DIRECTORY (0200000 octal = 65536)
    long fd = sys3(2, (long)target, 0200000, 0);
    if (fd < 0) {
        puts_fd(1, "ls: erro ao abrir diretorio '");
        puts_fd(1, target);
        puts_fd(1, "'\n");
        return 1;
    }

    uint8_t buf[2048];
    for (;;) {
        long nread = sys3(217, fd, (long)buf, sizeof(buf)); // SYS_getdents64
        if (nread <= 0) break;

        long pos = 0;
        while (pos < nread) {
            uint16_t reclen = *(uint16_t *)(buf + pos + 16);
            uint8_t dtype = *(uint8_t *)(buf + pos + 18);
            const char *name = (const char *)(buf + pos + 19);

            if (dtype == 4) {
                puts_fd(1, "  [DIR]  ");
                puts_fd(1, name);
                puts_fd(1, "/\n");
            } else {
                // Consulta tamanho via SYS_stat (4)
                char full[256];
                int p = 0;
                for (int i = 0; target[i] && p < 200; i++) full[p++] = target[i];
                if (p > 0 && full[p - 1] != '/' && full[p - 1] != '\\') full[p++] = '/';
                for (int i = 0; name[i] && p < 254; i++) full[p++] = name[i];
                full[p] = 0;

                uint8_t st[144];
                uint64_t sz = 0;
                if (sys2(4, (long)full, (long)st) == 0) {
                    sz = *(uint64_t *)(st + 48);
                }

                puts_fd(1, "  [ARQ]  ");
                puts_fd(1, name);
                int pad = 18 - slen(name);
                while (pad-- > 0) puts_fd(1, " ");
                put_u64(1, sz);
                puts_fd(1, " B\n");
            }
            if (reclen == 0) break;
            pos += reclen;
        }
    }

    sys1(3, fd);
    return 0;
}

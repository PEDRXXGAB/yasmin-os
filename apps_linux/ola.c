#include <stdint.h>

struct utsname {
    char sysname[65];
    char nodename[65];
    char release[65];
    char version[65];
    char machine[65];
    char domainname[65];
};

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

static long slen(const char *s) {
    long n = 0;
    while (s[n]) n++;
    return n;
}

static void print(const char *s) {
    sys3(1, 1, (long)s, slen(s)); // Linux SYS_write(stdout)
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
    struct utsname u;
    long pid = sys1(39, 0);          // Linux SYS_getpid
    sys1(63, (long)&u);              // Linux SYS_uname

    print("Ola do Linux AMD64 rodando em RING 3!\n\n");
    print("Sistema detectado (uname): "); print(u.sysname); print("\n");
    print("Versao do kernel: "); print(u.release); print("\n");
    print("Arquitetura: "); print(u.machine); print("\n");
    print("Meu PID (SYS_getpid): "); print_u64((uint64_t)pid); print("\n\n");
    print("Sem kernel Linux! Executado 100% pelo Yasmin OS!\n");

    sys1(231, 0); // Linux SYS_exit_group(0)
}

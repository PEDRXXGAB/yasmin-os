#ifndef YASMIN_LIBC_H
#define YASMIN_LIBC_H

#include <stdint.h>
#include <stddef.h>
#include <stdarg.h>

static inline long __sys1(long n, long a1) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
    return r;
}

static inline long __sys3(long n, long a1, long a2, long a3) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return r;
}

static size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void *memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

static void *memset(void *dst, int c, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    for (size_t i = 0; i < n; i++) d[i] = (uint8_t)c;
    return dst;
}

/* Alocador simples via SYS_brk (12) */
static uintptr_t __heap_cur = 0;
static uintptr_t __heap_end = 0;

static void *malloc(size_t size) {
    if (size == 0) size = 16;
    size = (size + 15) & ~(size_t)15;
    if (__heap_cur == 0) {
        __heap_cur = (uintptr_t)__sys1(12, 0);
        __heap_end = __heap_cur;
    }
    if (__heap_cur + size > __heap_end) {
        uintptr_t req = (__heap_cur + size + 4095) & ~(uintptr_t)4095;
        uintptr_t got = (uintptr_t)__sys1(12, (long)req);
        if (got < __heap_cur + size) return NULL;
        __heap_end = got;
    }
    void *ptr = (void *)__heap_cur;
    __heap_cur += size;
    return ptr;
}

static void free(void *ptr) { (void)ptr; }

/* File I/O POSIX via VFS */
typedef struct { int fd; } YFILE;
static YFILE *fopen(const char *path, const char *mode) {
    int flags = 0;
    if (mode[0] == 'w') flags = 01101;      /* O_WRONLY | O_CREAT | O_TRUNC */
    else if (mode[0] == 'a') flags = 02101; /* O_WRONLY | O_CREAT | O_APPEND */
    long fd = __sys3(2, (long)path, flags, 0644);
    if (fd < 0) return NULL;
    YFILE *f = (YFILE *)malloc(sizeof(YFILE));
    if (!f) { __sys1(3, fd); return NULL; }
    f->fd = (int)fd;
    return f;
}

static size_t fread(void *ptr, size_t sz, size_t nmemb, YFILE *f) {
    long n = __sys3(0, f->fd, (long)ptr, (long)(sz * nmemb));
    return n > 0 ? (size_t)n / sz : 0;
}

static size_t fwrite(const void *ptr, size_t sz, size_t nmemb, YFILE *f) {
    long n = __sys3(1, f->fd, (long)ptr, (long)(sz * nmemb));
    return n > 0 ? (size_t)n / sz : 0;
}

static void fclose(YFILE *f) {
    if (f) __sys1(3, f->fd);
}

static void __puts_fd(int fd, const char *s) {
    __sys3(1, fd, (long)s, (long)strlen(s));
}

static void __put_i64(int fd, long long v) {
    char tmp[24], out[24];
    int i = 0, p = 0;
    if (v == 0) { __puts_fd(fd, "0"); return; }
    if (v < 0) { out[p++] = '-'; v = -v; }
    while (v > 0) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
    __puts_fd(fd, out);
}

static void printf(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    char ch[2] = {0, 0};
    for (size_t i = 0; fmt[i]; i++) {
        if (fmt[i] == '%' && fmt[i + 1]) {
            i++;
            if (fmt[i] == 's') {
                const char *s = va_arg(ap, const char *);
                __puts_fd(1, s ? s : "(null)");
            } else if (fmt[i] == 'd' || fmt[i] == 'l') {
                if (fmt[i] == 'l' && fmt[i + 1] == 'd') i++;
                __put_i64(1, va_arg(ap, long long));
            } else {
                ch[0] = fmt[i];
                __puts_fd(1, ch);
            }
        } else {
            ch[0] = fmt[i];
            __puts_fd(1, ch);
        }
    }
    va_end(ap);
}

#define YASMIN_MAIN(fn) \
    int fn(int argc, char **argv); \
    __asm__( \
        ".global _start\n" \
        "_start:\n" \
        "    mov (%rsp), %rdi\n" \
        "    lea 8(%rsp), %rsi\n" \
        "    andq $-16, %rsp\n" \
        "    call " #fn "\n" \
        "    mov %rax, %rdi\n" \
        "    mov $231, %rax\n" \
        "    syscall\n" \
    ); \
    int fn(int argc, char **argv)

#endif

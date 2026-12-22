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

static void *memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if (d < s) {
        for (size_t i = 0; i < n; i++) d[i] = s[i];
    } else if (d > s) {
        for (size_t i = n; i > 0; i--) d[i - 1] = s[i - 1];
    }
    return dst;
}

static int strcmp(const char *a, const char *b) {
    while (*a && (*a == *b)) { a++; b++; }
    return (unsigned char)*a - (unsigned char)*b;
}

static int strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != b[i] || !a[i]) return (unsigned char)a[i] - (unsigned char)b[i];
    }
    return 0;
}

static char *strcpy(char *dst, const char *src) {
    char *r = dst;
    while ((*dst++ = *src++));
    return r;
}

static char *strchr(const char *s, int c) {
    while (*s) {
        if (*s == (char)c) return (char *)s;
        s++;
    }
    return c == 0 ? (char *)s : NULL;
}

static char *strtok(char *s, const char *delim) {
    static char *next = NULL;
    if (s) next = s;
    if (!next) return NULL;
    while (*next && strchr(delim, *next)) next++;
    if (!*next) { next = NULL; return NULL; }
    char *start = next;
    while (*next && !strchr(delim, *next)) next++;
    if (*next) *next++ = 0;
    else next = NULL;
    return start;
}

static int usleep(uint64_t usec) {
    struct { long tv_sec; long tv_nsec; } ts;
    ts.tv_sec = (long)(usec / 1000000ULL);
    ts.tv_nsec = (long)((usec % 1000000ULL) * 1000ULL);
    return (int)__sys3(35, (long)&ts, 0, 0);
}

/* Alocador simples via SYS_brk (12) com cabecalho de 16 bytes para realloc */
static uintptr_t __heap_cur = 0;
static uintptr_t __heap_end = 0;

static void *malloc(size_t size) {
    if (size == 0) size = 16;
    size_t payload = (size + 15) & ~(size_t)15;
    size_t total = payload + 16;
    if (__heap_cur == 0) {
        __heap_cur = (uintptr_t)__sys1(12, 0);
        __heap_end = __heap_cur;
    }
    if (__heap_cur + total > __heap_end) {
        uintptr_t req = (__heap_cur + total + 4095) & ~(uintptr_t)4095;
        uintptr_t got = (uintptr_t)__sys1(12, (long)req);
        if (got < __heap_cur + total) return NULL;
        __heap_end = got;
    }
    size_t *hdr = (size_t *)__heap_cur;
    hdr[0] = size;
    __heap_cur += total;
    return (void *)(hdr + 2);
}

static void *calloc(size_t nmemb, size_t size) {
    size_t total = nmemb * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

static void *realloc(void *ptr, size_t new_size) {
    if (!ptr) return malloc(new_size);
    size_t old_size = ((size_t *)ptr)[-2];
    if (new_size <= old_size) return ptr;
    void *np = malloc(new_size);
    if (np) memcpy(np, ptr, old_size);
    return np;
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

static int snprintf(char *buf, size_t cap, const char *fmt, ...) {
    if (!buf || cap == 0) return 0;
    va_list ap;
    va_start(ap, fmt);
    size_t out = 0;
    for (size_t i = 0; fmt[i]; i++) {
        if (fmt[i] == '%' && fmt[i + 1]) {
            i++;
            if (fmt[i] == 's') {
                const char *s = va_arg(ap, const char *);
                if (!s) s = "(null)";
                while (*s) {
                    if (out + 1 < cap) buf[out] = *s;
                    out++;
                    s++;
                }
            } else if (fmt[i] == 'd' || fmt[i] == 'l') {
                if (fmt[i] == 'l' && fmt[i + 1] == 'd') i++;
                long long v = va_arg(ap, long long);
                char tmp[24];
                int k = 0;
                if (v == 0) { tmp[k++] = '0'; }
                else {
                    if (v < 0) {
                        if (out + 1 < cap) buf[out] = '-';
                        out++;
                        v = -v;
                    }
                    while (v > 0) { tmp[k++] = (char)('0' + (v % 10)); v /= 10; }
                }
                while (k > 0) {
                    if (out + 1 < cap) buf[out] = tmp[--k];
                    out++;
                }
            } else {
                if (out + 1 < cap) buf[out] = fmt[i];
                out++;
            }
        } else {
            if (out + 1 < cap) buf[out] = fmt[i];
            out++;
        }
    }
    buf[out < cap ? out : cap - 1] = 0;
    va_end(ap);
    return (int)out;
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

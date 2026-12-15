#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/eventfd.h>
#include <sys/syscall.h>

static volatile int shared_counter = 0;
static volatile int thread_done = 0;
static uint8_t thread_stack[16384] __attribute__((aligned(16)));

static void run_clone_thread_test(void) {
    void *stack_top = thread_stack + sizeof(thread_stack);
    long tid = 0;
    // clone(CLONE_VM|CLONE_FS|CLONE_FILES|CLONE_SIGHAND|CLONE_THREAD = 0x10F00, stack_top)
    __asm__ volatile(
        "mov $56, %%rax\n"
        "mov $0x10f00, %%rdi\n"
        "mov %1, %%rsi\n"
        "xor %%rdx, %%rdx\n"
        "xor %%r10, %%r10\n"
        "xor %%r8, %%r8\n"
        "syscall\n"
        "mov %%rax, %0\n"
        : "=r"(tid)
        : "r"(stack_top)
        : "rax", "rdi", "rsi", "rdx", "r10", "r8", "rcx", "r11", "memory"
    );
    if (tid == 0) {
        // Thread filha compartilhando CR3!
        shared_counter = 777;
        thread_done = 1;
        __asm__ volatile("mov $60, %%rax; xor %%rdi, %%rdi; syscall" ::: "rax", "rdi");
    } else {
        for (int i = 0; i < 40 && !thread_done; i++) usleep(10000);
        printf("[THREAD] clone(CLONE_THREAD) TID=%ld | shared_counter=%d (%s)\n",
               tid, shared_counter, shared_counter == 777 ? "OK" : "FAIL");
    }
}

int main(void) {
    printf("=== TESTE YASMIN OS PACOCA (EXT2 + SYMLINKS + IPC + THREADS) ===\n");

    // 1. Leitura case-sensitive direto do RootFS EXT2 (/etc/os-release)
    int fd = open("/etc/os-release", O_RDONLY);
    if (fd >= 0) {
        char buf[256];
        ssize_t n = read(fd, buf, sizeof(buf) - 1);
        close(fd);
        if (n > 0) {
            buf[n] = 0;
            printf("[EXT2] /etc/os-release (%ld bytes):\n%s", (long)n, buf);
        }
    } else {
        printf("[EXT2] Falha ao abrir /etc/os-release\n");
    }

    // 2. Symlink real no EXT2: /lib64/ld-linux-x86-64.so.2 -> yld.so
    int lfd = open("/lib64/ld-linux-x86-64.so.2", O_RDONLY);
    if (lfd >= 0) {
        unsigned char magic[4] = {0};
        ssize_t n = read(lfd, magic, 4);
        close(lfd);
        printf("[EXT2 SYMLINK] /lib64/ld-linux-x86-64.so.2 -> %ldB magic=%02X %c%c%c (OK!)\n",
               (long)n, magic[0], magic[1], magic[2], magic[3]);
    } else {
        printf("[EXT2 SYMLINK] Falha ao abrir /lib64/ld-linux-x86-64.so.2\n");
    }

    // 3. eventfd2()
    int efd = eventfd(0, 0);
    if (efd >= 0) {
        uint64_t wv = 42, rv = 0;
        if (write(efd, &wv, 8) == 8 && read(efd, &rv, 8) == 8) {
            printf("[EVENTFD] write(42) -> read(%llu) (OK!)\n", (unsigned long long)rv);
        }
        close(efd);
    }

    // 4. socketpair(AF_UNIX)
    int sv[2] = {-1, -1};
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0) {
        const char *msg = "Wayland-IPC-OK";
        char rbuf[32] = {0};
        if (write(sv[1], msg, strlen(msg)) > 0) {
            ssize_t rn = read(sv[0], rbuf, sizeof(rbuf) - 1);
            if (rn > 0) printf("[SOCKETPAIR] AF_UNIX recebido: '%s' (OK!)\n", rbuf);
        }
        close(sv[0]); close(sv[1]);
    }

    // 5. Thread POSIX real (clone CLONE_THREAD compartilhando CR3!)
    run_clone_thread_test();
    return 0;
}

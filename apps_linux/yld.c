#include <stdint.h>

static inline long sys3(long n, long a1, long a2, long a3) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return r;
}

static void prints(const char *s) {
    long len = 0;
    while (s[len]) len++;
    sys3(1, 1, (long)s, len);
}

static void print_hex(uint64_t v) {
    char buf[19];
    const char *hex = "0123456789abcdef";
    buf[0] = '0'; buf[1] = 'x';
    for (int i = 0; i < 16; i++) {
        buf[2 + i] = hex[(v >> (60 - i * 4)) & 0xF];
    }
    buf[18] = 0;
    prints(buf);
}

// Entry point do Dynamic Linker do Yasmin OS (/LINUX/YLD.SO)!
// Le o vetor auxiliar System V AMD64 (AT_BASE=7, AT_ENTRY=9) e salta para o executavel principal!
__attribute__((used)) static void yld_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    uint64_t *envp = sp + 1 + argc + 1;
    while (*envp != 0) envp++;
    uint64_t *auxv = envp + 1;

    uint64_t at_base = 0, at_entry = 0;
    while (auxv[0] != 0) {
        if (auxv[0] == 7) at_base = auxv[1];
        if (auxv[0] == 9) at_entry = auxv[1];
        auxv += 2;
    }

    prints("[YLD.SO] Carregador Dinamico ELF64 (PT_INTERP) ativo!\n");
    prints("[YLD.SO] AT_BASE="); print_hex(at_base);
    prints("  AT_ENTRY="); print_hex(at_entry);
    prints("\n[YLD.SO] Transferindo controle para o executavel principal...\n");

    if (at_entry != 0) {
        void (*entry_fn)(void) = (void (*)(void))at_entry;
        entry_fn();
    }
    sys3(60, 0, 0, 0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile(
        "mov %rsp, %rdi\n"
        "and $-16, %rsp\n"
        "call yld_main\n"
    );
}

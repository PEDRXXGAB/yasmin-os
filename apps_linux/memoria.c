#include <stdint.h>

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
static inline long sys5(long n, long a1, long a2, long a3, long a4, long a5) {
    long r;
    register long r10 __asm__("r10") = a4;
    register long r8 __asm__("r8") = a5;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
    return r;
}

#define W 340
#define H 370

static const uint8_t VALS[16] = { 0,3,5,1, 4,0,2,6, 7,2,6,3, 1,7,4,5 };
static const uint32_t COLS[8] = { 0xFF4D7A, 0xB856FF, 0x3A92FF, 0x2CE0E8, 0x4CE886, 0xFFD447, 0xFF8C42, 0xE84393 };
static const char *SYMS[8] = { "A", "B", "C", "D", "E", "F", "G", "H" };

static uint8_t state[16]; // 0=fechada, 1=aberta, 2=par encontrado
static int first_i = -1, pairs = 0;

static void reset_mem(void) {
    for (int i = 0; i < 16; i++) state[i] = 0;
    first_i = -1; pairs = 0;
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x162234);
    sys5(501, 0, 0, W, 38, 0x6A2A9C);
    sys5(502, 14, 11, (long)"Jogo da Memoria Vista (Purble Pairs)", 12, 0xFFFFFF);

    for (int i = 0; i < 16; i++) {
        int r = i / 4, c = i % 4;
        int x = 22 + c * 76, y = 50 + r * 72;
        if (state[i] == 0) {
            sys5(501, x, y, 68, 64, 0x2E5888);
            sys5(502, x + 28, y + 24, (long)"?", 16, 0x9BC4EC);
        } else {
            uint8_t v = VALS[i];
            sys5(501, x, y, 68, 64, COLS[v]);
            sys5(502, x + 27, y + 23, (long)SYMS[v], 18, 0xFFFFFF);
        }
    }

    sys5(501, W - 96, 336, 80, 24, 0x3A74B4);
    sys5(502, W - 82, 341, (long)"Reiniciar", 11, 0xFFFFFF);
    sys5(502, 18, 342, (long)(pairs == 8 ? "Parabens! Todos os 8 pares!" : "Encontre os 8 pares coloridos!"), 11, 0xCFE6FF);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Memoria Vista (Purble Pairs)", W, H);
    reset_mem();
    render();
    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty == 0) sys1(231, 0);
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my >= 336 && mx >= W - 96) { reset_mem(); render(); continue; }
            for (int i = 0; i < 16; i++) {
                int r = i / 4, c = i % 4;
                int x = 22 + c * 76, y = 50 + r * 72;
                if (mx >= x && mx < x + 68 && my >= y && my < y + 64 && state[i] == 0) {
                    state[i] = 1;
                    if (first_i < 0) {
                        first_i = i;
                        render();
                    } else {
                        render();
                        if (VALS[first_i] == VALS[i]) {
                            state[first_i] = 2; state[i] = 2; pairs++;
                            sys2(516, 987, 60);
                        } else {
                            sys1(505, 450);
                            state[first_i] = 0; state[i] = 0;
                        }
                        first_i = -1;
                        render();
                    }
                    break;
                }
            }
        }
    }
}

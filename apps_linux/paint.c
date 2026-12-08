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

static inline long sys5(long n, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a4;
    register long r8 __asm__("r8") = a5;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
    return ret;
}

static const uint32_t PALETTE[6] = {
    0x6A1B9A, // Roxo Yasmin
    0xF06292, // Rosa
    0x1E88E5, // Azul Aero
    0x2E7D32, // Verde Esmeralda
    0xEF6C00, // Laranja Vista
    0x18222C  // Preto
};

static void draw_toolbar(int active_idx) {
    sys5(501, 0, 0, 460, 44, 0xDCEAF6);
    sys5(501, 0, 44, 460, 1, 0x9EBAD2);
    for (int i = 0; i < 6; i++) {
        int x = 12 + i * 42;
        uint32_t border = (i == active_idx) ? 0x111111 : 0x8CA6BE;
        sys5(501, x - 2, 7, 34, 30, border);
        sys5(501, x, 9, 30, 26, PALETTE[i]);
    }
    // Botao Limpar
    sys5(501, 286, 8, 86, 28, 0x5A8AB4);
    sys5(501, 287, 9, 84, 26, 0xF2F8FD);
    sys5(502, 304, 15, (long)"Limpar", 14, 0x183856);
    sys5(502, 384, 16, (long)"ELF64", 13, 0x6A1B9A);
}

static void clear_canvas(int active_idx) {
    sys5(501, 0, 45, 460, 315, 0xFFFFFF);
    draw_toolbar(active_idx);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Paint (Linux .ELF Ring 3)", 460, 360);

    int color_idx = 0;
    clear_canvas(color_idx);

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        uint32_t ty = ev[0];
        int mx = (int)ev[1];
        int my = (int)ev[2];

        if (ty == 1 && my < 44) {
            for (int i = 0; i < 6; i++) {
                int bx = 12 + i * 42;
                if (mx >= bx && mx < bx + 32) {
                    color_idx = i;
                    draw_toolbar(color_idx);
                    sys3(503, 0, 0, 0);
                }
            }
            if (mx >= 286 && mx < 372) {
                clear_canvas(color_idx);
            }
        } else if ((ty == 1 || ty == 2) && my >= 48) {
            sys5(501, mx - 4, my - 4, 9, 9, PALETTE[color_idx]);
            sys3(503, 0, 0, 0);
        }
    }

    sys1(231, 0);
}

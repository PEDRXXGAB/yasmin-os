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

#define W 440
#define H 300

static int station = 0;
static int playing = 1;
static int step = 0;

static const char *ST_NAMES[4] = {
    "Lo-Fi Chill Beats",
    "Synthwave 1984 FM",
    "Chiptune 8-Bit Radio",
    "Vista Aero Ambient"
};
static const uint32_t ST_COLS[4] = { 0x8E44AD, 0xE84393, 0x00B894, 0x0984E3 };
static const uint32_t MELODY[4][8] = {
    { 330, 392, 440, 392, 349, 392, 440, 523 },
    { 262, 330, 392, 523, 494, 392, 330, 294 },
    { 523, 659, 784, 659, 880, 784, 659, 523 },
    { 294, 370, 440, 587, 440, 370, 330, 294 },
};

static void render(void) {
    sys5(501, 0, 0, W, H, 0x12141C);
    sys5(501, 0, 0, W, 44, ST_COLS[station]);
    sys5(502, 16, 13, (long)"Yasmin Radio & Lo-Fi AC'97 (Edicao Cocada)", 13, 0xFFFFFF);

    // Estacao atual + Equalizador animado de 14 barras
    sys5(501, 16, 56, W - 32, 92, 0x1B202E);
    sys5(502, 28, 66, (long)ST_NAMES[station], 15, 0xFFFFFF);
    sys5(502, 28, 86, (long)(playing ? "TOCANDO AO VIVO • Intel AC'97 DMA" : "PAUSADO"), 11, playing ? 0x52F59A : 0xA8B8C8);

    for (int i = 0; i < 14; i++) {
        int bh = playing ? (10 + ((step * 13 + i * 17) % 38)) : 6;
        sys5(501, 28 + i * 26, 140 - bh, 18, bh, ST_COLS[station]);
    }

    // 4 botoes de estacao
    for (int i = 0; i < 4; i++) {
        int bx = 16 + (i % 2) * 208;
        int by = 160 + (i / 2) * 40;
        sys5(501, bx, by, 198, 32, (station == i) ? ST_COLS[i] : 0x242B3D);
        sys5(502, bx + 12, by + 9, (long)ST_NAMES[i], 11, 0xFFFFFF);
    }

    // Botao Tocar / Pausar
    sys5(501, 16, 250, W - 32, 34, playing ? 0xC83E4D : 0x27AE60);
    sys5(502, 148, 260, (long)(playing ? "Pausar Radio" : "> Tocar Radio"), 13, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Radio Lo-Fi AC'97", W, H);
    render();
    uint32_t ev[3];
    int tick = 0;
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) sys1(231, 0);
        if (r > 0 && ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my >= 250 && my <= 284) {
                playing = !playing;
                render();
            } else if (my >= 160 && my <= 232) {
                int col = (mx >= 224) ? 1 : 0;
                int row = (my >= 200) ? 1 : 0;
                station = row * 2 + col;
                playing = 1;
                render();
            }
        }
        tick++;
        if (playing && tick >= 7) {
            tick = 0;
            sys2(516, MELODY[station][step & 7], 65);
            step++;
            render();
        }
        sys1(505, 45);
    }
}

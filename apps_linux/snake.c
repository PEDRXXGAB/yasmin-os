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

#define W 420
#define H 360
#define GW 20
#define GH 14
#define CELL 18

static int sx[256], sy[256];
static int slen_body = 4;
static int dx = 1, dy = 0;
static int fx = 12, fy = 7;
static int score = 0;
static int alive = 1;
static uint32_t rng = 0x5941534Du;

static uint32_t next_rand(void) {
    rng = rng * 1664525u + 1013904223u;
    return rng >> 16;
}

static void u32_str(int v, char *o) {
    char t[12]; int i = 0, p = 0;
    if (v <= 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static void reset_game(void) {
    slen_body = 4;
    for (int i = 0; i < slen_body; i++) { sx[i] = 8 - i; sy[i] = 7; }
    dx = 1; dy = 0;
    fx = 14; fy = 7;
    score = 0;
    alive = 1;
}

static void redraw(void) {
    // Cabecalho Aero
    sys5(501, 0, 0, W, 38, 0xDCEAF8);
    char hdr[48] = "Snake Aero  |  Pontos: ";
    char num[12]; u32_str(score, num);
    int p = 23, q = 0;
    while (num[q]) hdr[p++] = num[q++];
    hdr[p] = 0;
    sys5(502, 12, 11, (long)hdr, 14, 0x163858);

    // Botao Reiniciar
    sys5(501, 316, 6, 92, 26, 0x3674B2);
    sys5(501, 317, 7, 90, 24, 0xF0F7FF);
    sys5(502, 330, 12, (long)"Reiniciar", 12, 0x14385A);

    // Tabuleiro escuro
    int ox = 30, oy = 46;
    sys5(501, ox - 2, oy - 2, GW * CELL + 4, GH * CELL + 4, 0x628CB6);
    sys5(501, ox, oy, GW * CELL, GH * CELL, 0x0E1A28);

    // Comida vermelha brilhante
    sys5(501, ox + fx * CELL + 2, oy + fy * CELL + 2, CELL - 4, CELL - 4, 0xF04858);

    // Corpo da cobra
    for (int i = 0; i < slen_body; i++) {
        uint32_t col = (i == 0) ? 0x58F288 : 0x26B864;
        sys5(501, ox + sx[i] * CELL + 1, oy + sy[i] * CELL + 1, CELL - 2, CELL - 2, col);
    }

    if (!alive) {
        sys5(501, ox + 70, oy + 96, 220, 54, 0x1C2E42);
        sys5(502, ox + 106, oy + 114, (long)"GAME OVER! (Reiniciar)", 13, 0xFF968E);
    }

    // Controles direcionais clicaveis no rodape + dica WASD/Setas
    sys5(501, 0, 308, W, 52, 0xEAF2FA);
    sys5(502, 14, 326, (long)"Use WASD / Setas ou clique:", 11, 0x22466A);
    const char *dirs[4] = { "<", "^", "v", ">" };
    for (int i = 0; i < 4; i++) {
        int bx = 226 + i * 44;
        sys5(501, bx, 316, 38, 32, 0x5886B0);
        sys5(501, bx + 1, 317, 36, 30, 0xFFFFFF);
        sys5(502, bx + 14, 325, (long)dirs[i], 13, 0x14385A);
    }
    sys3(503, 0, 0, 0);
}

static void step_snake(void) {
    if (!alive) return;
    int nx = sx[0] + dx;
    int ny = sy[0] + dy;
    if (nx < 0 || nx >= GW || ny < 0 || ny >= GH) { alive = 0; return; }
    for (int i = 0; i < slen_body; i++) {
        if (sx[i] == nx && sy[i] == ny) { alive = 0; return; }
    }
    int ate = (nx == fx && ny == fy);
    if (ate && slen_body < 240) slen_body++;
    for (int i = slen_body - 1; i > 0; i--) { sx[i] = sx[i - 1]; sy[i] = sy[i - 1]; }
    sx[0] = nx; sy[0] = ny;
    if (ate) {
        score += 10;
        fx = (int)(next_rand() % GW);
        fy = (int)(next_rand() % GH);
    }
}

void _start(void) {
    sys3(500, (long)"Snake Aero (Jogo ELF64 Ring 3)", W, H);
    reset_game();
    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        uint32_t ty = ev[0];
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (mx >= 316 && mx < 408 && my < 38) {
                reset_game();
            } else if (my >= 312) {
                if (mx >= 226 && mx < 264 && dx != 1) { dx = -1; dy = 0; step_snake(); }
                else if (mx >= 270 && mx < 308 && dy != 1) { dx = 0; dy = -1; step_snake(); }
                else if (mx >= 314 && mx < 352 && dy != -1) { dx = 0; dy = 1; step_snake(); }
                else if (mx >= 358 && mx < 396 && dx != -1) { dx = 1; dy = 0; step_snake(); }
            } else {
                step_snake();
            }
            redraw();
        } else if (ty == 3) {
            char c = (char)ev[1];
            if ((c == 'w' || c == 'W') && dy != 1) { dx = 0; dy = -1; }
            else if ((c == 's' || c == 'S') && dy != -1) { dx = 0; dy = 1; }
            else if ((c == 'a' || c == 'A') && dx != 1) { dx = -1; dy = 0; }
            else if ((c == 'd' || c == 'D') && dx != -1) { dx = 1; dy = 0; }
            else if (c == 'r' || c == 'R') { reset_game(); redraw(); continue; }
            step_snake();
            redraw();
        }
    }
    sys1(231, 0);
}

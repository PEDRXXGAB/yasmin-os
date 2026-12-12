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

#define W 420
#define H 336
#define ARENA_H 286
#define INV_ROWS 3
#define INV_COLS 7

static int ship_x = W / 2 - 16;
static int bullet_active = 0, bx = 0, by = 0;
static uint8_t inv_alive[INV_ROWS][INV_COLS];
static int inv_ox = 32, inv_oy = 44, inv_dir = 1;
static int score = 0, wave = 1, alive_count = INV_ROWS * INV_COLS;

static void reset_wave(void) {
    for (int r = 0; r < INV_ROWS; r++)
        for (int c = 0; c < INV_COLS; c++)
            inv_alive[r][c] = 1;
    inv_ox = 32;
    inv_oy = 44;
    inv_dir = 1;
    alive_count = INV_ROWS * INV_COLS;
    bullet_active = 0;
}

static void u32_str(int v, char *buf) {
    if (v == 0) { buf[0] = '0'; buf[1] = 0; return; }
    char t[12];
    int n = 0;
    while (v > 0 && n < 11) { t[n++] = (char)('0' + (v % 10)); v /= 10; }
    for (int i = 0; i < n; i++) buf[i] = t[n - 1 - i];
    buf[n] = 0;
}

static void render(void) {
    // Espaco estrelado
    sys5(501, 0, 0, W, ARENA_H, 0x090E1C);
    for (int i = 0; i < 24; i++) {
        int sx = (i * 53 + 17) % (W - 8);
        int sy = (i * 37 + 29) % (ARENA_H - 16);
        sys5(501, sx, sy, 2, 2, (i & 1) ? 0x8EB8E8 : 0xFFFFFF);
    }

    // HUD superior
    sys5(501, 0, 0, W, 28, 0x162440);
    sys5(502, 12, 7, (long)"Yasmin Starfighter (Ring 3)  |  PONTOS:", 12, 0xCFE6FF);
    char nb[12];
    u32_str(score, nb);
    sys5(502, 272, 7, (long)nb, 13, 0x52F59A);
    sys5(502, 336, 7, (long)"ONDA:", 11, 0xA8C6E8);
    u32_str(wave, nb);
    sys5(502, 382, 7, (long)nb, 12, 0xFFD44D);

    // Invasores (3 fileiras com cores diferentes)
    const uint32_t rcol[3] = { 0xFF4D88, 0xB856FF, 0x38D4FF };
    for (int r = 0; r < INV_ROWS; r++) {
        for (int c = 0; c < INV_COLS; c++) {
            if (!inv_alive[r][c]) continue;
            int ix = inv_ox + c * 46;
            int iy = inv_oy + r * 32;
            sys5(501, ix + 4, iy, 22, 16, rcol[r]);
            sys5(501, ix, iy + 5, 30, 8, rcol[r]);
            sys5(501, ix + 8, iy + 4, 4, 4, 0x090E1C);
            sys5(501, ix + 18, iy + 4, 4, 4, 0x090E1C);
        }
    }

    // Laser
    if (bullet_active) {
        sys5(501, bx, by, 4, 14, 0xFFE84A);
    }

    // Nave do Jogador
    int sy = ARENA_H - 34;
    sys5(501, ship_x + 12, sy, 8, 10, 0x48E4FF);
    sys5(501, ship_x + 4, sy + 8, 24, 12, 0x2C96E8);
    sys5(501, ship_x, sy + 14, 32, 8, 0xD8F2FF);

    // Rodape controles clicaveis
    sys5(501, 0, ARENA_H, W, H - ARENA_H, 0x16243A);
    sys5(502, 12, ARENA_H + 17, (long)"A/D mover  |  ESPACO atirar", 11, 0xA8CEEE);
    const char *btns[3] = { "<", "ATIRAR", ">" };
    int bx0[3] = { 216, 266, 358 };
    int bw0[3] = { 42, 84, 42 };
    for (int i = 0; i < 3; i++) {
        sys5(501, bx0[i], ARENA_H + 10, bw0[i], 30, i == 1 ? 0xC8387A : 0x2F66A4);
        sys5(502, bx0[i] + (i == 1 ? 16 : 16), ARENA_H + 18, (long)btns[i], 12, 0xFFFFFF);
    }
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Starfighter (Ring 3)", W, H);
    reset_wave();
    render();

    uint32_t ev[3];
    int tick = 0;
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) sys1(231, 0);
        if (r > 0) {
            if (ev[0] == 1) { // MouseDown
                int mx = (int)ev[1], my = (int)ev[2];
                if (my >= ARENA_H) {
                    if (mx >= 216 && mx <= 258 && ship_x > 12) ship_x -= 18;
                    else if (mx >= 358 && mx <= 400 && ship_x < W - 44) ship_x += 18;
                    else if (mx >= 266 && mx <= 350 && !bullet_active) {
                        bullet_active = 1; bx = ship_x + 14; by = ARENA_H - 42;
                        sys2(516, 1040, 30);
                    }
                }
            } else if (ev[0] == 3) { // KeyChar
                char ch = (char)(ev[1] & 0xFF);
                if ((ch == 'a' || ch == 'A') && ship_x > 12) ship_x -= 16;
                else if ((ch == 'd' || ch == 'D') && ship_x < W - 44) ship_x += 16;
                else if (ch == ' ' && !bullet_active) {
                    bullet_active = 1; bx = ship_x + 14; by = ARENA_H - 42;
                    sys2(516, 1040, 30);
                }
            }
        }

        if (bullet_active) {
            by -= 12;
            if (by < 30) {
                bullet_active = 0;
            } else {
                for (int r0 = 0; r0 < INV_ROWS && bullet_active; r0++) {
                    for (int c0 = 0; c0 < INV_COLS && bullet_active; c0++) {
                        if (!inv_alive[r0][c0]) continue;
                        int ix = inv_ox + c0 * 46;
                        int iy = inv_oy + r0 * 32;
                        if (bx + 4 >= ix && bx <= ix + 30 && by <= iy + 16 && by + 14 >= iy) {
                            inv_alive[r0][c0] = 0;
                            bullet_active = 0;
                            score += 100;
                            alive_count--;
                            sys2(516, 520, 45);
                            if (alive_count <= 0) {
                                wave++;
                                reset_wave();
                            }
                        }
                    }
                }
            }
        }

        tick++;
        if (tick >= 4) {
            tick = 0;
            inv_ox += inv_dir * 4;
            if (inv_ox > 86 || inv_ox < 12) {
                inv_dir = -inv_dir;
                inv_oy += 8;
                if (inv_oy > 140) inv_oy = 44;
            }
        }

        render();
        sys1(505, 35);
    }
}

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

#define W 360
#define H 380

static int player_lane = 1; // 0, 1, 2
static int road_scroll = 0;
static int score = 0;
static int game_over = 0;
static int enemy_lane[3] = { 0, 2, 1 };
static int enemy_y[3] = { 60, -70, -200 };
static uint32_t rng = 0x51A7F321;

static uint32_t next_rand(void) {
    rng ^= rng << 13;
    rng ^= rng >> 17;
    rng ^= rng << 5;
    return rng;
}

static void fill_rect(int x, int y, int w, int h, uint32_t c) {
    sys5(501, x, y, w, h, c);
}
static void draw_text(int x, int y, const char *s, uint32_t c) {
    sys5(502, x, y, (long)s, 11, c);
}

static void int_to_str(int v, char *buf) {
    char tmp[16];
    int n = 0;
    if (v <= 0) { buf[0] = '0'; buf[1] = 0; return; }
    while (v > 0 && n < 15) { tmp[n++] = (char)('0' + (v % 10)); v /= 10; }
    for (int i = 0; i < n; i++) buf[i] = tmp[n - 1 - i];
    buf[n] = 0;
}

static void draw_car(int x, int y, uint32_t body, uint32_t stripe) {
    // Rodas
    fill_rect(x - 3, y + 6, 4, 12, 0x111111);
    fill_rect(x + 33, y + 6, 4, 12, 0x111111);
    fill_rect(x - 3, y + 34, 4, 12, 0x111111);
    fill_rect(x + 33, y + 34, 4, 12, 0x111111);
    // Carroceria
    fill_rect(x, y, 34, 52, body);
    fill_rect(x + 14, y + 2, 6, 48, stripe);
    // Para-brisa
    fill_rect(x + 5, y + 12, 24, 12, 0x98DCFF);
    fill_rect(x + 7, y + 34, 20, 8, 0x203448);
    // Farois
    fill_rect(x + 3, y, 6, 4, 0xFFF499);
    fill_rect(x + 25, y, 6, 4, 0xFFF499);
}

static void render(void) {
    // Grama lateral
    fill_rect(0, 32, W, H - 32, 0x247C3C);
    // Zebra lateral + asfalto
    fill_rect(64, 32, 232, H - 32, 0x2E343C);
    for (int y = 32; y < H; y += 24) {
        uint32_t zc = (((y + road_scroll) / 24) & 1) ? 0xD83232 : 0xF4F6FA;
        fill_rect(56, y, 8, 24, zc);
        fill_rect(296, y, 8, 24, zc);
    }
    // Faixas centrais
    for (int y = 32 + (road_scroll % 40) - 40; y < H; y += 40) {
        if (y + 20 > 32) {
            fill_rect(140, y < 32 ? 32 : y, 4, 20, 0xF4D448);
            fill_rect(216, y < 32 ? 32 : y, 4, 20, 0xF4D448);
        }
    }

    // Carros adversarios
    const uint32_t ecols[3] = { 0xD83848, 0xE69824, 0x8E44CC };
    for (int i = 0; i < 3; i++) {
        if (enemy_y[i] > 10 && enemy_y[i] < H) {
            int ex = 84 + enemy_lane[i] * 76;
            draw_car(ex, enemy_y[i], ecols[i], 0xFFFFFF);
        }
    }

    // Carro do jogador (Yasmin Turbo Azul)
    int px = 84 + player_lane * 76;
    draw_car(px, 294, 0x1E82E8, 0x9CE2FF);

    // HUD Superior
    fill_rect(0, 0, W, 32, 0x122640);
    draw_text(10, 10, "YASMIN TURBO GP", 0x8CE2FF);
    char sc[16];
    int_to_str(score, sc);
    draw_text(168, 10, "PONTOS:", 0xDCEEFF);
    draw_text(228, 10, sc, 0xFFE464);

    if (game_over) {
        fill_rect(68, 146, 224, 82, 0x14243A);
        fill_rect(70, 148, 220, 78, 0x223858);
        draw_text(122, 164, "BATEU! GAME OVER", 0xFF7A7A);
        draw_text(90, 190, "Clique ou aperte R para reiniciar", 0xEAF4FF);
    } else {
        draw_text(10, H - 18, "A/D ou clique na pista para desviar!", 0xEAF8EE);
    }

    sys1(503, 0);
}

static void reset_game(void) {
    player_lane = 1;
    score = 0;
    game_over = 0;
    enemy_lane[0] = 0; enemy_y[0] = 60;
    enemy_lane[1] = 2; enemy_y[1] = -70;
    enemy_lane[2] = 1; enemy_y[2] = -200;
}

void _start(void) {
    sys3(500, (long)"Yasmin Turbo GP (Corrida Arcade)", W, H);
    render();

    uint32_t ev[3];
    int tick = 0;
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) break;
        if (r > 0) {
            if (ev[0] == 1) {
                if (game_over) {
                    reset_game();
                } else {
                    int mx = (int)ev[1];
                    if (mx < 140) player_lane = 0;
                    else if (mx < 220) player_lane = 1;
                    else player_lane = 2;
                    sys2(514, 520, 18);
                }
            } else if (ev[0] == 3) {
                char ch = (char)ev[1];
                if (game_over && (ch == 'r' || ch == 'R' || ch == '\r' || ch == ' ')) {
                    reset_game();
                } else if (!game_over) {
                    if ((ch == 'a' || ch == 'A') && player_lane > 0) { player_lane--; sys2(514, 520, 18); }
                    if ((ch == 'd' || ch == 'D') && player_lane < 2) { player_lane++; sys2(514, 580, 18); }
                }
            }
            render();
        }
        tick++;
        if (!game_over && (tick % 140 == 0)) {
            road_scroll += 10;
            score++;
            for (int i = 0; i < 3; i++) {
                enemy_y[i] += 8;
                if (enemy_y[i] > H + 10) {
                    enemy_y[i] = -60 - (int)(next_rand() % 90);
                    enemy_lane[i] = (int)(next_rand() % 3);
                }
                if (enemy_lane[i] == player_lane && enemy_y[i] + 46 >= 296 && enemy_y[i] <= 342) {
                    game_over = 1;
                    sys2(514, 180, 120);
                }
            }
            render();
        }
        sys1(24, 0);
    }
    sys1(60, 0);
}

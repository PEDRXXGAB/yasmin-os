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
#define ARENA_H 290
#define B_ROWS 5
#define B_COLS 8

static uint8_t bricks[B_ROWS][B_COLS];
static int pad_x = W / 2 - 36;
static int ball_x = W / 2, ball_y = 210, vx = 4, vy = -4;
static int score = 0, lives = 3;

static const uint32_t RCOLS[B_ROWS] = { 0xFF4D7A, 0xB856FF, 0x3A92FF, 0x2CE0E8, 0x4CE886 };

static void reset_game(void) {
    for (int r = 0; r < B_ROWS; r++)
        for (int c = 0; c < B_COLS; c++)
            bricks[r][c] = 1;
    pad_x = W / 2 - 36;
    ball_x = W / 2;
    ball_y = 210;
    vx = 4;
    vy = -4;
    score = 0;
    lives = 3;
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
    sys5(501, 0, 0, W, ARENA_H, 0x0C1524);
    sys5(501, 0, 0, W, 28, 0x1D3558);
    sys5(502, 12, 7, (long)"Yasmin Arkanoid Aero  |  PONTOS:", 12, 0xD8EEFF);
    char nb[12];
    u32_str(score, nb);
    sys5(502, 232, 7, (long)nb, 13, 0x52F59A);
    sys5(502, 326, 7, (long)"VIDAS:", 11, 0xA8C6E8);
    u32_str(lives, nb);
    sys5(502, 378, 7, (long)nb, 12, 0xFF7096);

    // Blocos coloridos com brilho Aero
    for (int r = 0; r < B_ROWS; r++) {
        for (int c = 0; c < B_COLS; c++) {
            if (!bricks[r][c]) continue;
            int bx = 14 + c * 49;
            int by = 40 + r * 20;
            sys5(501, bx, by, 45, 15, RCOLS[r]);
            sys5(501, bx + 2, by + 2, 41, 3, 0xFFFFFF);
        }
    }

    // Raquete
    sys5(501, pad_x, ARENA_H - 22, 72, 10, 0x54C8FF);
    sys5(501, pad_x + 4, ARENA_H - 20, 64, 3, 0xFFFFFF);

    // Bola
    sys5(501, ball_x - 5, ball_y - 5, 10, 10, 0xFFE652);

    // Rodape controles
    sys5(501, 0, ARENA_H, W, H - ARENA_H, 0x182840);
    sys5(502, 12, ARENA_H + 15, (long)"A/D ou clique nas setas:", 11, 0xB8D8F8);
    sys5(501, 210, ARENA_H + 8, 54, 28, 0x2F66A4);
    sys5(502, 232, ARENA_H + 15, (long)"<", 13, 0xFFFFFF);
    sys5(501, 272, ARENA_H + 8, 54, 28, 0x2F66A4);
    sys5(502, 294, ARENA_H + 15, (long)">", 13, 0xFFFFFF);
    sys5(501, 334, ARENA_H + 8, 74, 28, 0x9B34B8);
    sys5(502, 352, ARENA_H + 15, (long)"Novo", 12, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Arkanoid Aero (Ring 3)", W, H);
    reset_game();
    render();

    uint32_t ev[3];
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) sys1(231, 0);
        if (r > 0) {
            if (ev[0] == 1) {
                int mx = (int)ev[1], my = (int)ev[2];
                if (my >= ARENA_H) {
                    if (mx >= 210 && mx <= 264 && pad_x > 8) pad_x -= 28;
                    else if (mx >= 272 && mx <= 326 && pad_x < W - 80) pad_x += 28;
                    else if (mx >= 334) reset_game();
                } else {
                    pad_x = mx - 36;
                    if (pad_x < 4) pad_x = 4;
                    if (pad_x > W - 76) pad_x = W - 76;
                }
            } else if (ev[0] == 3) {
                char ch = (char)(ev[1] & 0xFF);
                if ((ch == 'a' || ch == 'A') && pad_x > 8) pad_x -= 22;
                else if ((ch == 'd' || ch == 'D') && pad_x < W - 80) pad_x += 22;
                else if (ch == 'r' || ch == 'R') reset_game();
            }
        }

        // Fisica da bola
        ball_x += vx;
        ball_y += vy;
        if (ball_x < 8) { ball_x = 8; vx = -vx; }
        if (ball_x > W - 8) { ball_x = W - 8; vx = -vx; }
        if (ball_y < 34) { ball_y = 34; vy = -vy; }

        // Rebote na raquete
        if (vy > 0 && ball_y >= ARENA_H - 27 && ball_y <= ARENA_H - 14 && ball_x >= pad_x - 4 && ball_x <= pad_x + 76) {
            vy = -vy;
            sys2(516, 660, 25);
        }

        // Colisao com blocos
        for (int br = 0; br < B_ROWS; br++) {
            for (int bc = 0; bc < B_COLS; bc++) {
                if (!bricks[br][bc]) continue;
                int bx = 14 + bc * 49;
                int by = 40 + br * 20;
                if (ball_x + 5 >= bx && ball_x - 5 <= bx + 45 && ball_y + 5 >= by && ball_y - 5 <= by + 15) {
                    bricks[br][bc] = 0;
                    vy = -vy;
                    score += 50;
                    sys2(516, 880 + br * 80, 30);
                }
            }
        }

        if (ball_y > ARENA_H) {
            lives--;
            if (lives <= 0) {
                reset_game();
            } else {
                ball_x = W / 2; ball_y = 210; vy = -4;
            }
        }

        render();
        sys1(505, 30);
    }
}

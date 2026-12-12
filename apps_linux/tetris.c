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
#define H 340
#define COLS 10
#define ROWS 16
#define CELL 18
#define BX 16
#define BY 36

static const uint32_t COLORS[8] = {
    0x0E1824, // vazio
    0x2CE0FF, // I - ciano
    0xFFD43B, // O - amarelo
    0xC054FF, // T - roxo Yasmin
    0x44E07A, // S - verde
    0xFF5470, // Z - rosa/vermelho
    0x3A86FF, // J - azul
    0xFF922B, // L - laranja
};

// 7 pecas x 4 rotacoes (bitmask 4x4 = 16 bits)
static const uint16_t SHAPES[7][4] = {
    { 0x0F00, 0x2222, 0x00F0, 0x4444 }, // I
    { 0x6600, 0x6600, 0x6600, 0x6600 }, // O
    { 0x4E00, 0x4640, 0x0E40, 0x4C40 }, // T
    { 0x6C00, 0x4620, 0x06C0, 0x8C40 }, // S
    { 0xC600, 0x2640, 0x0C60, 0x4C80 }, // Z
    { 0x8E00, 0x6440, 0x0E20, 0x44C0 }, // J
    { 0x2E00, 0x4460, 0x0E80, 0xC440 }, // L
};

static uint8_t board[ROWS][COLS];
static int cur_type = 0, cur_rot = 0, cur_x = 3, cur_y = 0;
static int next_type = 2;
static int score = 0, lines = 0, game_over = 0;
static uint32_t rng_state = 0x5A3F19C3;

static int next_piece_type(void) {
    rng_state = rng_state * 1664525u + 1013904223u;
    return (int)((rng_state >> 16) % 7);
}

static int cell_at(int type, int rot, int r, int c) {
    uint16_t m = SHAPES[type][rot & 3];
    return (m >> (15 - (r * 4 + c))) & 1;
}

static int fits(int type, int rot, int px, int py) {
    for (int r = 0; r < 4; r++) {
        for (int c = 0; c < 4; c++) {
            if (!cell_at(type, rot, r, c)) continue;
            int nx = px + c;
            int ny = py + r;
            if (nx < 0 || nx >= COLS || ny >= ROWS) return 0;
            if (ny >= 0 && board[ny][nx] != 0) return 0;
        }
    }
    return 1;
}

static void spawn_piece(void) {
    cur_type = next_type;
    next_type = next_piece_type();
    cur_rot = 0;
    cur_x = 3;
    cur_y = 0;
    if (!fits(cur_type, cur_rot, cur_x, cur_y)) {
        game_over = 1;
        sys2(516, 220, 120);
    }
}

static void reset_game(void) {
    for (int r = 0; r < ROWS; r++)
        for (int c = 0; c < COLS; c++)
            board[r][c] = 0;
    score = 0;
    lines = 0;
    game_over = 0;
    next_type = next_piece_type();
    spawn_piece();
}

static void lock_piece(void) {
    for (int r = 0; r < 4; r++) {
        for (int c = 0; c < 4; c++) {
            if (!cell_at(cur_type, cur_rot, r, c)) continue;
            int ny = cur_y + r;
            int nx = cur_x + c;
            if (ny >= 0 && ny < ROWS && nx >= 0 && nx < COLS) {
                board[ny][nx] = (uint8_t)(cur_type + 1);
            }
        }
    }
    int cleared = 0;
    for (int r = ROWS - 1; r >= 0; r--) {
        int full = 1;
        for (int c = 0; c < COLS; c++) {
            if (board[r][c] == 0) { full = 0; break; }
        }
        if (full) {
            cleared++;
            for (int rr = r; rr > 0; rr--)
                for (int c = 0; c < COLS; c++)
                    board[rr][c] = board[rr - 1][c];
            for (int c = 0; c < COLS; c++) board[0][c] = 0;
            r++;
        }
    }
    if (cleared > 0) {
        lines += cleared;
        score += cleared * cleared * 100;
        sys2(516, 780 + cleared * 110, 65);
    } else {
        score += 10;
    }
    spawn_piece();
}

static void u32_to_str(int v, char *buf) {
    if (v == 0) { buf[0] = '0'; buf[1] = 0; return; }
    char tmp[16];
    int n = 0;
    while (v > 0 && n < 15) { tmp[n++] = (char)('0' + (v % 10)); v /= 10; }
    for (int i = 0; i < n; i++) buf[i] = tmp[n - 1 - i];
    buf[n] = 0;
}

static void draw_block(int x, int y, uint32_t col) {
    sys5(501, x, y, CELL - 1, CELL - 1, col);
    sys5(501, x + 2, y + 2, CELL - 6, 3, 0xFFFFFF);
}

static void render(void) {
    // Fundo Aero escuro
    sys5(501, 0, 0, W, H, 0x162234);
    // Cabecalho
    sys5(501, 0, 0, W, 28, 0x243B5C);
    sys5(502, 14, 8, (long)"Yasmin Tetris Aero  |  WASD / Cliques", 12, 0xFFFFFF);

    // Moldura do tabuleiro
    sys5(501, BX - 2, BY - 2, COLS * CELL + 4, ROWS * CELL + 4, 0x5A92CC);
    sys5(501, BX, BY, COLS * CELL, ROWS * CELL, 0x0C1420);

    // Grade sutil
    for (int r = 0; r < ROWS; r++) {
        for (int c = 0; c < COLS; c++) {
            uint8_t v = board[r][c];
            if (v != 0) {
                draw_block(BX + c * CELL, BY + r * CELL, COLORS[v]);
            } else {
                sys5(501, BX + c * CELL + 8, BY + r * CELL + 8, 2, 2, 0x1A283C);
            }
        }
    }

    // Peca atual
    if (!game_over) {
        for (int r = 0; r < 4; r++) {
            for (int c = 0; c < 4; c++) {
                if (cell_at(cur_type, cur_rot, r, c)) {
                    int dy = cur_y + r;
                    if (dy >= 0) {
                        draw_block(BX + (cur_x + c) * CELL, BY + dy * CELL, COLORS[cur_type + 1]);
                    }
                }
            }
        }
    }

    // Painel lateral direito
    int px = BX + COLS * CELL + 14;
    sys5(501, px, BY, 118, 124, 0x1E3048);
    sys5(502, px + 10, BY + 10, (long)"PONTOS:", 11, 0x9BC4EC);
    char num[16];
    u32_to_str(score, num);
    sys5(502, px + 10, BY + 26, (long)num, 15, 0xFFFFFF);

    sys5(502, px + 10, BY + 54, (long)"LINHAS:", 11, 0x9BC4EC);
    u32_to_str(lines, num);
    sys5(502, px + 10, BY + 70, (long)num, 15, 0x52F096);

    sys5(502, px + 10, BY + 98, (long)"PROXIMA:", 11, 0x9BC4EC);

    // Mini preview da proxima peca
    sys5(501, px, BY + 132, 118, 70, 0x121E2E);
    for (int r = 0; r < 4; r++) {
        for (int c = 0; c < 4; c++) {
            if (cell_at(next_type, 0, r, c)) {
                sys5(501, px + 26 + c * 15, BY + 144 + r * 14, 13, 12, COLORS[next_type + 1]);
            }
        }
    }

    // Controles clicaveis
    const char *lbl[4] = { "<", "^", "v", ">" };
    for (int i = 0; i < 4; i++) {
        int cx = px + (i % 2) * 60;
        int cy = BY + 212 + (i / 2) * 34;
        sys5(501, cx, cy, 54, 28, 0x2F5E94);
        sys5(502, cx + 22, cy + 7, (long)lbl[i], 13, 0xFFFFFF);
    }

    // Botao Novo Jogo
    sys5(501, px, BY + 282, 114, 26, 0x9B30B8);
    sys5(502, px + 22, BY + 289, (long)"Novo Jogo", 12, 0xFFFFFF);

    if (game_over) {
        sys5(501, BX + 14, BY + 110, 152, 54, 0xA81C38);
        sys5(502, BX + 42, BY + 122, (long)"GAME OVER", 15, 0xFFFFFF);
        sys5(502, BX + 24, BY + 144, (long)"Clique Novo Jogo", 11, 0xFFD8E0);
    }

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Tetris (Ring 3)", W, H);
    reset_game();
    render();

    int tick = 0;
    for (;;) {
        long ev = sys1(507, 0); // poll_event
        int dirty = 0;
        if (ev > 0) {
            long kind = ev >> 32;
            if (kind == 1) { // clique
                int mx = (int)((ev >> 16) & 0xFFFF);
                int my = (int)(ev & 0xFFFF);
                int px = BX + COLS * CELL + 14;
                if (mx >= px && mx <= px + 114 && my >= BY + 282 && my <= BY + 308) {
                    reset_game();
                    dirty = 1;
                } else if (!game_over) {
                    if (mx >= px && mx <= px + 54 && my >= BY + 212 && my <= BY + 240) {
                        if (fits(cur_type, cur_rot, cur_x - 1, cur_y)) cur_x--;
                        dirty = 1;
                    } else if (mx >= px + 60 && mx <= px + 114 && my >= BY + 212 && my <= BY + 240) {
                        if (fits(cur_type, (cur_rot + 1) & 3, cur_x, cur_y)) cur_rot = (cur_rot + 1) & 3;
                        dirty = 1;
                    } else if (mx >= px && mx <= px + 54 && my >= BY + 246 && my <= BY + 274) {
                        if (fits(cur_type, cur_rot, cur_x, cur_y + 1)) cur_y++;
                        else lock_piece();
                        dirty = 1;
                    } else if (mx >= px + 60 && mx <= px + 114 && my >= BY + 246 && my <= BY + 274) {
                        if (fits(cur_type, cur_rot, cur_x + 1, cur_y)) cur_x++;
                        dirty = 1;
                    }
                }
            } else if (kind == 2) { // teclado
                char ch = (char)(ev & 0xFF);
                if (ch == 'r' || ch == 'R') { reset_game(); dirty = 1; }
                else if (!game_over) {
                    if (ch == 'a' || ch == 'A') { if (fits(cur_type, cur_rot, cur_x - 1, cur_y)) cur_x--; dirty = 1; }
                    else if (ch == 'd' || ch == 'D') { if (fits(cur_type, cur_rot, cur_x + 1, cur_y)) cur_x++; dirty = 1; }
                    else if (ch == 'w' || ch == 'W') { if (fits(cur_type, (cur_rot + 1) & 3, cur_x, cur_y)) cur_rot = (cur_rot + 1) & 3; dirty = 1; }
                    else if (ch == 's' || ch == 'S' || ch == ' ') {
                        if (fits(cur_type, cur_rot, cur_x, cur_y + 1)) cur_y++;
                        else lock_piece();
                        dirty = 1;
                    }
                }
            } else if (kind == 3) {
                sys1(231, 0);
            }
        }
        tick++;
        if (!game_over && tick >= 14) {
            tick = 0;
            if (fits(cur_type, cur_rot, cur_x, cur_y + 1)) {
                cur_y++;
            } else {
                lock_piece();
            }
            dirty = 1;
        }
        if (dirty) render();
        sys1(505, 35);
    }
}

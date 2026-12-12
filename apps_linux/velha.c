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

#define W 310
#define H 340
#define GX 35
#define GY 58
#define CELL 76
#define GAP 6

static int grid[9]; // 0=vazio, 1=X (Voce), 2=O (IA)
static int status = 0; // 0=jogando, 1=X venceu, 2=O venceu, 3=empate
static int wins_x = 0, wins_o = 0, draws = 0;

static const int LINES[8][3] = {
    {0,1,2}, {3,4,5}, {6,7,8},
    {0,3,6}, {1,4,7}, {2,5,8},
    {0,4,8}, {2,4,6}
};

static int check_winner(void) {
    for (int i = 0; i < 8; i++) {
        int a = grid[LINES[i][0]];
        if (a != 0 && a == grid[LINES[i][1]] && a == grid[LINES[i][2]]) return a;
    }
    int full = 1;
    for (int i = 0; i < 9; i++) if (grid[i] == 0) { full = 0; break; }
    return full ? 3 : 0;
}

static int find_winning_move(int who) {
    for (int i = 0; i < 9; i++) {
        if (grid[i] != 0) continue;
        grid[i] = who;
        int w = check_winner();
        grid[i] = 0;
        if (w == who) return i;
    }
    return -1;
}

static void ai_move(void) {
    int mv = find_winning_move(2);
    if (mv < 0) mv = find_winning_move(1);
    if (mv < 0 && grid[4] == 0) mv = 4;
    const int pref[8] = {0, 2, 6, 8, 1, 3, 5, 7};
    if (mv < 0) {
        for (int i = 0; i < 8; i++) {
            if (grid[pref[i]] == 0) { mv = pref[i]; break; }
        }
    }
    if (mv >= 0) grid[mv] = 2;
}

static void reset_board(void) {
    for (int i = 0; i < 9; i++) grid[i] = 0;
    status = 0;
}

static void draw_x(int x, int y) {
    for (int i = 0; i < 44; i++) {
        sys5(501, x + 14 + i, y + 14 + i, 6, 6, 0x38D6FF);
        sys5(501, x + 58 - i, y + 14 + i, 6, 6, 0x38D6FF);
    }
}

static void draw_o(int x, int y) {
    sys5(501, x + 15, y + 15, 46, 46, 0xE652C8);
    sys5(501, x + 23, y + 23, 30, 30, 0x1A2A40);
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x142032);
    sys5(501, 0, 0, W, 38, 0x26446C);
    sys5(502, 16, 12, (long)"Jogo da Velha Aero  |  Voce (X) vs IA (O)", 12, 0xFFFFFF);

    // Tabuleiro 3x3
    for (int i = 0; i < 9; i++) {
        int r = i / 3;
        int c = i % 3;
        int cx = GX + c * (CELL + GAP);
        int cy = GY + r * (CELL + GAP);
        sys5(501, cx - 1, cy - 1, CELL + 2, CELL + 2, 0x4E82B8);
        sys5(501, cx, cy, CELL, CELL, 0x1A2A40);
        if (grid[i] == 1) draw_x(cx, cy);
        else if (grid[i] == 2) draw_o(cx, cy);
    }

    // Status e Placar
    const char *msg = "Sua vez! Clique em uma casa.";
    uint32_t msg_col = 0xD8ECFF;
    if (status == 1) { msg = "Voce venceu! (+1)"; msg_col = 0x52F096; }
    else if (status == 2) { msg = "A IA Yasmin venceu!"; msg_col = 0xFF78A8; }
    else if (status == 3) { msg = "Empate (Deu Velha)!"; msg_col = 0xFFD452; }
    sys5(502, 20, 304, (long)msg, 12, msg_col);

    // Botao Reiniciar
    sys5(501, W - 102, 298, 86, 28, 0x3A74B4);
    sys5(502, W - 90, 305, (long)"Reiniciar", 12, 0xFFFFFF);

    // Placar compacto no topo
    char score_buf[36];
    score_buf[0] = 'X'; score_buf[1] = ':'; score_buf[2] = (char)('0' + (wins_x % 10));
    score_buf[3] = ' '; score_buf[4] = ' ';
    score_buf[5] = 'O'; score_buf[6] = ':'; score_buf[7] = (char)('0' + (wins_o % 10));
    score_buf[8] = ' '; score_buf[9] = ' ';
    score_buf[10] = 'E'; score_buf[11] = ':'; score_buf[12] = (char)('0' + (draws % 10));
    score_buf[13] = 0;
    sys5(502, 118, 42, (long)score_buf, 11, 0xA8CEEE);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Jogo da Velha (Ring 3)", W, H);
    reset_board();
    render();

    for (;;) {
        long ev = sys1(504, 0); // wait_event
        long kind = ev >> 32;
        if (kind == 1) {
            int mx = (int)((ev >> 16) & 0xFFFF);
            int my = (int)(ev & 0xFFFF);
            if (mx >= W - 102 && mx <= W - 16 && my >= 298 && my <= 326) {
                reset_board();
                render();
                continue;
            }
            if (status == 0) {
                for (int i = 0; i < 9; i++) {
                    int r = i / 3;
                    int c = i % 3;
                    int cx = GX + c * (CELL + GAP);
                    int cy = GY + r * (CELL + GAP);
                    if (mx >= cx && mx <= cx + CELL && my >= cy && my <= cy + CELL && grid[i] == 0) {
                        grid[i] = 1;
                        status = check_winner();
                        if (status == 0) {
                            ai_move();
                            status = check_winner();
                        }
                        if (status == 1) { wins_x++; sys2(516, 880, 75); }
                        else if (status == 2) { wins_o++; sys2(516, 330, 90); }
                        else if (status == 3) { draws++; sys2(516, 520, 60); }
                        render();
                        break;
                    }
                }
            }
        } else if (kind == 3) {
            sys1(231, 0);
        }
    }
}

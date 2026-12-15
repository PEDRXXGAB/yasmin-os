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

#define W 368
#define H 396
#define BX 24
#define BY 42
#define CS 40

// Maiusculas = Brancas (Voce), Minusculas = Pretas (IA)
static char board[8][8];
static int sel_r = -1, sel_c = -1;
static int captured_w = 0, captured_b = 0;
static const char *status = "Sua vez (Brancas)! Clique na peca e depois no destino.";

static void reset_chess(void) {
    const char *init[8] = {
        "rnbqkbnr",
        "pppppppp",
        "........",
        "........",
        "........",
        "........",
        "PPPPPPPP",
        "RNBQKBNR"
    };
    for (int r = 0; r < 8; r++)
        for (int c = 0; c < 8; c++)
            board[r][c] = init[r][c];
    sel_r = -1; sel_c = -1;
    captured_w = 0; captured_b = 0;
    status = "Sua vez (Brancas)! Clique em uma peca branca.";
}

static int is_white(char p) { return p >= 'A' && p <= 'Z'; }
static int is_black(char p) { return p >= 'a' && p <= 'z'; }

static void ai_move_chess(void) {
    // Procura captura primeiro, depois avanco de peao/peca preta
    for (int r = 0; r < 7; r++) {
        for (int c = 0; c < 8; c++) {
            if (board[r][c] == 'p') {
                if (c > 0 && is_white(board[r + 1][c - 1])) {
                    board[r + 1][c - 1] = 'p'; board[r][c] = '.'; captured_w++; return;
                }
                if (c < 7 && is_white(board[r + 1][c + 1])) {
                    board[r + 1][c + 1] = 'p'; board[r][c] = '.'; captured_w++; return;
                }
            }
        }
    }
    for (int r = 1; r < 6; r++) {
        for (int c = 0; c < 8; c++) {
            if (board[r][c] == 'p' && board[r + 1][c] == '.') {
                board[r + 1][c] = 'p'; board[r][c] = '.'; return;
            }
        }
    }
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x162234);
    sys5(501, 0, 0, W, 34, 0x26446C);
    sys5(502, 14, 10, (long)"Xadrez Aero (Ring 3)  |  Brancas vs IA", 12, 0xFFFFFF);
    sys5(501, W - 82, 5, 70, 24, 0x3A74B4);
    sys5(502, W - 68, 10, (long)"Novo", 11, 0xFFFFFF);

    for (int r = 0; r < 8; r++) {
        for (int c = 0; c < 8; c++) {
            int x = BX + c * CS;
            int y = BY + r * CS;
            uint32_t sq = ((r + c) & 1) ? 0x4E78A8 : 0xDCE8F6;
            if (r == sel_r && c == sel_c) sq = 0x52D68A;
            sys5(501, x, y, CS, CS, sq);
            char p = board[r][c];
            if (p != '.') {
                char s[2] = { p, 0 };
                uint32_t bg = is_white(p) ? 0xFFFFFF : 0x1A2234;
                uint32_t fg = is_white(p) ? 0x14263C : 0xFF70B8;
                sys5(501, x + 6, y + 6, CS - 12, CS - 12, bg);
                sys5(502, x + 15, y + 12, (long)s, 14, fg);
            }
        }
    }
    sys5(502, 14, H - 24, (long)status, 11, 0xCFE6FF);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Xadrez Aero vs IA (Ring 3)", W, H);
    reset_chess();
    render();
    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty == 0) sys1(231, 0);
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 34 && mx >= W - 82) { reset_chess(); render(); continue; }
            if (mx >= BX && mx < BX + 8 * CS && my >= BY && my < BY + 8 * CS) {
                int c = (mx - BX) / CS;
                int r = (my - BY) / CS;
                if (sel_r < 0) {
                    if (is_white(board[r][c])) { sel_r = r; sel_c = c; status = "Escolha a casa de destino!"; render(); }
                } else {
                    if (!is_white(board[r][c]) && (r != sel_r || c != sel_c)) {
                        if (is_black(board[r][c])) captured_b++;
                        board[r][c] = board[sel_r][sel_c];
                        board[sel_r][sel_c] = '.';
                        sel_r = -1; sel_c = -1;
                        sys2(516, 780, 40);
                        ai_move_chess();
                        status = "IA moveu! Sua vez (Brancas).";
                    } else {
                        sel_r = -1; sel_c = -1;
                    }
                    render();
                }
            }
        }
    }
}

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

static uint8_t bd[8][8]; // 0=vazio, 1=Voce (Ciano), 2=IA (Rosa)
static int sr = -1, sc = -1;

static void reset_damas(void) {
    for (int r = 0; r < 8; r++) {
        for (int c = 0; c < 8; c++) {
            bd[r][c] = 0;
            if (((r + c) & 1) == 1) {
                if (r < 3) bd[r][c] = 2;
                else if (r > 4) bd[r][c] = 1;
            }
        }
    }
    sr = -1; sc = -1;
}

static void ai_damas(void) {
    for (int r = 0; r < 7; r++) {
        for (int c = 0; c < 8; c++) {
            if (bd[r][c] != 2) continue;
            if (c > 0 && bd[r + 1][c - 1] == 0) { bd[r + 1][c - 1] = 2; bd[r][c] = 0; return; }
            if (c < 7 && bd[r + 1][c + 1] == 0) { bd[r + 1][c + 1] = 2; bd[r][c] = 0; return; }
        }
    }
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x162234);
    sys5(501, 0, 0, W, 34, 0x2A4870);
    sys5(502, 14, 10, (long)"Damas Aero (Ring 3)  |  Ciano vs Rosa", 12, 0xFFFFFF);
    sys5(501, W - 82, 5, 70, 24, 0x9B34B8);
    sys5(502, W - 68, 10, (long)"Novo", 11, 0xFFFFFF);

    for (int r = 0; r < 8; r++) {
        for (int c = 0; c < 8; c++) {
            int x = BX + c * CS, y = BY + r * CS;
            uint32_t sq = ((r + c) & 1) ? 0x2C4666 : 0xE2ECF8;
            if (r == sr && c == sc) sq = 0x52D68A;
            sys5(501, x, y, CS, CS, sq);
            if (bd[r][c] == 1) sys5(501, x + 7, y + 7, CS - 14, CS - 14, 0x38D6FF);
            else if (bd[r][c] == 2) sys5(501, x + 7, y + 7, CS - 14, CS - 14, 0xFF5490);
        }
    }
    sys5(502, 16, H - 24, (long)"Clique em uma peca ciano e depois na diagonal livre!", 11, 0xCFE6FF);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Damas Aero vs IA (Ring 3)", W, H);
    reset_damas();
    render();
    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty == 0) sys1(231, 0);
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 34 && mx >= W - 82) { reset_damas(); render(); continue; }
            if (mx >= BX && mx < BX + 8 * CS && my >= BY && my < BY + 8 * CS) {
                int c = (mx - BX) / CS, r = (my - BY) / CS;
                if (sr < 0) {
                    if (bd[r][c] == 1) { sr = r; sc = c; render(); }
                } else {
                    int dr = sr - r, dc = (c > sc) ? (c - sc) : (sc - c);
                    if (bd[r][c] == 0 && ((dr == 1 && dc == 1) || (dr == 2 && dc == 2))) {
                        if (dr == 2) bd[(sr + r) / 2][(sc + c) / 2] = 0;
                        bd[r][c] = 1; bd[sr][sc] = 0; sr = -1; sc = -1;
                        sys2(516, 880, 40);
                        ai_damas();
                    } else { sr = -1; sc = -1; }
                    render();
                }
            }
        }
    }
}

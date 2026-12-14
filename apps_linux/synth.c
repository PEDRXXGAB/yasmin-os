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
#define ROWS 6
#define COLS 8

static const uint32_t FREQS[ROWS] = { 1046, 880, 784, 659, 587, 523 };
static const char *NAMES[ROWS] = { "C6", "A5", "G5", "E5", "D5", "C5" };
static const uint32_t RCOLS[ROWS] = { 0xFF5490, 0xC65BFF, 0x4E8CFF, 0x2CE0FF, 0x4EE88A, 0xFFD447 };

static uint8_t grid[ROWS][COLS];
static int playing = 0;
static int cur_step = 0;

static void load_preset(void) {
    for (int r = 0; r < ROWS; r++)
        for (int c = 0; c < COLS; c++)
            grid[r][c] = 0;
    grid[5][0] = 1; grid[3][1] = 1; grid[2][2] = 1; grid[0][3] = 1;
    grid[2][4] = 1; grid[3][5] = 1; grid[4][6] = 1; grid[5][7] = 1;
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x121A2A);
    sys5(501, 0, 0, W, 38, 0x243A64);
    sys5(502, 14, 11, (long)"Yasmin Synth Studio  |  Sequenciador AC'97 (Ring 3)", 12, 0xFFFFFF);

    int gx = 52, gy = 52, cw = 44, ch = 30;
    for (int r = 0; r < ROWS; r++) {
        sys5(502, 16, gy + r * (ch + 4) + 8, (long)NAMES[r], 12, RCOLS[r]);
        for (int c = 0; c < COLS; c++) {
            int cx = gx + c * (cw + 4);
            int cy = gy + r * (ch + 4);
            uint32_t col = grid[r][c] ? RCOLS[r] : ((playing && c == cur_step) ? 0x284060 : 0x1C283A);
            sys5(501, cx, cy, cw, ch, col);
            if (grid[r][c]) {
                sys5(501, cx + 4, cy + 4, cw - 8, 4, 0xFFFFFF);
            }
        }
    }

    int by = 262;
    sys5(501, 16, by, 126, 26, playing ? 0xC84636 : 0x2CA85C);
    sys5(502, 32, by + 6, (long)(playing ? "Parar Loop" : "> Tocar Loop"), 12, 0xFFFFFF);

    sys5(501, 154, by, 108, 26, 0x3A6EA8);
    sys5(502, 174, by + 6, (long)"Melodia", 12, 0xFFFFFF);

    sys5(501, 274, by, 96, 26, 0x526278);
    sys5(502, 298, by + 6, (long)"Limpar", 12, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Synth Studio AC'97", W, H);
    load_preset();
    render();

    uint32_t ev[3];
    int tick = 0;
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) sys1(231, 0);
        if (r > 0 && ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            int gx = 52, gy = 52, cw = 44, ch = 30;
            if (my >= 262 && my <= 288) {
                if (mx >= 16 && mx <= 142) { playing = !playing; tick = 0; }
                else if (mx >= 154 && mx <= 262) { load_preset(); }
                else if (mx >= 274 && mx <= 370) {
                    for (int rr = 0; rr < ROWS; rr++)
                        for (int cc = 0; cc < COLS; cc++)
                            grid[rr][cc] = 0;
                }
                render();
            } else if (mx >= gx && my >= gy) {
                int c = (mx - gx) / (cw + 4);
                int row = (my - gy) / (ch + 4);
                if (c >= 0 && c < COLS && row >= 0 && row < ROWS) {
                    grid[row][c] ^= 1;
                    if (grid[row][c]) sys2(516, FREQS[row], 70);
                    render();
                }
            }
        }
        if (playing) {
            tick++;
            if (tick >= 6) {
                tick = 0;
                for (int row = 0; row < ROWS; row++) {
                    if (grid[row][cur_step]) {
                        sys2(516, FREQS[row], 85);
                        break;
                    }
                }
                cur_step = (cur_step + 1) % COLS;
                render();
            }
        }
        sys1(505, 35);
    }
}

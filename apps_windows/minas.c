#include <windows.h>

#define GRID 8
#define MINES 10

static unsigned char board[GRID][GRID];
static unsigned char shown[GRID][GRID];
static int game_state = 0; // 0=jogando, 1=vitoria, 2=derrota
static unsigned int rng = 0x12345678u;

static unsigned int next_rand(void) {
    rng ^= rng << 13;
    rng ^= rng >> 17;
    rng ^= rng << 5;
    return rng;
}

static void draw_box(HDC dc, int x, int y, int w, int h, COLORREF col) {
    RECT r = { x, y, x + w, y + h };
    HBRUSH br = CreateSolidBrush(col);
    FillRect(dc, &r, br);
    DeleteObject(br);
}

static void draw_str(HDC dc, int x, int y, const char *s, COLORREF col) {
    int len = 0;
    while (s[len]) len++;
    SetTextColor(dc, col);
    TextOutA(dc, x, y, s, len);
}

static void init_game(void) {
    for (int r = 0; r < GRID; r++)
        for (int c = 0; c < GRID; c++) { board[r][c] = 0; shown[r][c] = 0; }
    int placed = 0;
    while (placed < MINES) {
        int r = (int)(next_rand() % GRID);
        int c = (int)(next_rand() % GRID);
        if (board[r][c] != 9) { board[r][c] = 9; placed++; }
    }
    for (int r = 0; r < GRID; r++) {
        for (int c = 0; c < GRID; c++) {
            if (board[r][c] == 9) continue;
            int cnt = 0;
            for (int dr = -1; dr <= 1; dr++)
                for (int dc = -1; dc <= 1; dc++) {
                    int nr = r + dr, nc = c + dc;
                    if (nr >= 0 && nr < GRID && nc >= 0 && nc < GRID && board[nr][nc] == 9) cnt++;
                }
            board[r][c] = (unsigned char)cnt;
        }
    }
    game_state = 0;
}

static void reveal_cell(int r, int c) {
    if (r < 0 || r >= GRID || c < 0 || c >= GRID || shown[r][c]) return;
    shown[r][c] = 1;
    if (board[r][c] == 0) {
        for (int dr = -1; dr <= 1; dr++)
            for (int dc = -1; dc <= 1; dc++)
                if (dr != 0 || dc != 0) reveal_cell(r + dr, c + dc);
    }
}

static void redraw(HWND hwnd) {
    HDC dc = GetDC(hwnd);
    draw_box(dc, 0, 0, 320, 370, RGB(224, 236, 248));
    draw_box(dc, 12, 10, 296, 36, RGB(42, 108, 166));
    const char *st = game_state == 1 ? "VITORIA! Clique em Novo" :
                     game_state == 2 ? "BOOM! Clique em Novo" : "Campo Minado Vista (Win32)";
    draw_str(dc, 20, 20, st, RGB(255, 255, 255));

    draw_box(dc, 244, 15, 56, 26, RGB(240, 248, 255));
    draw_str(dc, 256, 20, "Novo", RGB(20, 62, 108));

    int cell = 34;
    int gx = 24, gy = 58;
    for (int r = 0; r < GRID; r++) {
        for (int c = 0; c < GRID; c++) {
            int x = gx + c * cell;
            int y = gy + r * cell;
            if (!shown[r][c]) {
                draw_box(dc, x, y, cell - 2, cell - 2, RGB(88, 146, 204));
                draw_box(dc, x + 2, y + 2, cell - 6, (cell - 6) / 2, RGB(144, 198, 242));
            } else if (board[r][c] == 9) {
                draw_box(dc, x, y, cell - 2, cell - 2, RGB(214, 58, 52));
                draw_str(dc, x + 11, y + 8, "*", RGB(255, 255, 255));
            } else {
                draw_box(dc, x, y, cell - 2, cell - 2, RGB(242, 248, 254));
                if (board[r][c] > 0) {
                    char ch[2] = { (char)('0' + board[r][c]), 0 };
                    COLORREF col = board[r][c] == 1 ? RGB(24, 88, 206) :
                                   board[r][c] == 2 ? RGB(28, 134, 62) : RGB(196, 44, 38);
                    draw_str(dc, x + 11, y + 8, ch, col);
                }
            }
        }
    }
    ReleaseDC(hwnd, dc);
}

void WinMainCRTStartup(void) {
    init_game();
    HWND hwnd = CreateWindowExA(
        0, "YasminMinas", "Campo Minado (Win32 .EXE)",
        WS_OVERLAPPEDWINDOW, 140, 90, 320, 370,
        NULL, NULL, NULL, NULL
    );
    redraw(hwnd);

    MSG msg;
    while (GetMessageA(&msg, hwnd, 0, 0) > 0) {
        if (msg.message == WM_LBUTTONDOWN) {
            int mx = (int)(msg.lParam & 0xFFFF);
            int my = (int)((msg.lParam >> 16) & 0xFFFF);
            if (mx >= 244 && mx <= 300 && my >= 15 && my <= 41) {
                init_game();
                redraw(hwnd);
                continue;
            }
            if (game_state == 0 && mx >= 24 && my >= 58) {
                int c = (mx - 24) / 34;
                int r = (my - 58) / 34;
                if (r >= 0 && r < GRID && c >= 0 && c < GRID && !shown[r][c]) {
                    if (board[r][c] == 9) {
                        for (int i = 0; i < GRID; i++)
                            for (int j = 0; j < GRID; j++)
                                if (board[i][j] == 9) shown[i][j] = 1;
                        game_state = 2;
                    } else {
                        reveal_cell(r, c);
                        int rem = 0;
                        for (int i = 0; i < GRID; i++)
                            for (int j = 0; j < GRID; j++)
                                if (!shown[i][j] && board[i][j] != 9) rem++;
                        if (rem == 0) game_state = 1;
                    }
                    redraw(hwnd);
                }
            }
        }
    }
    ExitProcess(0);
}

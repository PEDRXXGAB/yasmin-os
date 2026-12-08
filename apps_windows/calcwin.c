#include <windows.h>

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

static void i64_to_str(long long v, char *out) {
    char tmp[24];
    int p = 0, i = 0;
    if (v == 0) { out[0] = '0'; out[1] = 0; return; }
    if (v < 0) { out[p++] = '-'; v = -v; }
    while (v > 0 && i < 20) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
}

static const char *KEYS[16] = {
    "7", "8", "9", "/",
    "4", "5", "6", "*",
    "1", "2", "3", "-",
    "C", "0", "=", "+"
};

static void redraw_calc(HWND hwnd, long long val, long long acc, char op, int has_err) {
    HDC dc = GetDC(hwnd);
    // Fundo claro estilo Windows Vista
    draw_box(dc, 0, 0, 300, 370, RGB(230, 239, 248));
    // Visor LCD brilhante estilo Vista
    draw_box(dc, 14, 14, 272, 68, RGB(134, 166, 194));
    draw_box(dc, 16, 16, 268, 64, RGB(246, 252, 255));
    draw_box(dc, 16, 16, 268, 22, RGB(224, 240, 252));

    if (op != 0) {
        char top[32];
        i64_to_str(acc, top);
        int l = 0; while (top[l]) l++;
        top[l++] = ' '; top[l++] = op; top[l] = 0;
        draw_str(dc, 24, 18, top, RGB(72, 108, 140));
    } else {
        draw_str(dc, 24, 18, "Win32 PE64 Ring 3", RGB(96, 128, 156));
    }

    char disp[32];
    if (has_err) {
        draw_str(dc, 24, 46, "Erro: Div/0", RGB(196, 38, 38));
    } else {
        i64_to_str(val, disp);
        draw_str(dc, 24, 46, disp, RGB(14, 34, 56));
    }

    // Grade 4x4 de botoes estilo Vista Aero
    for (int i = 0; i < 16; i++) {
        int col = i % 4;
        int row = i / 4;
        int bx = 14 + col * 70;
        int by = 96 + row * 64;
        int is_op = (col == 3);
        int is_eq = (i == 14);
        int is_clr = (i == 12);

        COLORREF border = is_eq ? RGB(38, 114, 178) : is_clr ? RGB(182, 68, 62) : RGB(138, 168, 196);
        COLORREF top_c = is_eq ? RGB(108, 188, 242) : is_clr ? RGB(246, 156, 148) : is_op ? RGB(226, 238, 250) : RGB(248, 251, 255);
        COLORREF bot_c = is_eq ? RGB(44, 128, 192) : is_clr ? RGB(212, 82, 74) : is_op ? RGB(198, 218, 238) : RGB(226, 236, 246);
        COLORREF txt_c = (is_eq || is_clr) ? RGB(255, 255, 255) : RGB(20, 46, 72);

        draw_box(dc, bx, by, 62, 54, border);
        draw_box(dc, bx + 1, by + 1, 60, 26, top_c);
        draw_box(dc, bx + 1, by + 27, 60, 26, bot_c);
        draw_str(dc, bx + 25, by + 17, KEYS[i], txt_c);
    }

    ReleaseDC(hwnd, dc);
}

void WinMainCRTStartup(void) {
    HWND hwnd = CreateWindowExA(
        0, "YasminCalc", "Calculadora (Win32 .EXE Ring 3)",
        WS_OVERLAPPEDWINDOW, 100, 100, 300, 370,
        NULL, NULL, NULL, NULL
    );

    long long cur = 0, acc = 0;
    char op = 0;
    int fresh = 1, err = 0;

    redraw_calc(hwnd, cur, acc, op, err);

    MSG msg;
    while (GetMessageA(&msg, hwnd, 0, 0) > 0) {
        if (msg.message == WM_LBUTTONDOWN) {
            int mx = (int)(msg.lParam & 0xFFFF);
            int my = (int)((msg.lParam >> 16) & 0xFFFF);
            for (int i = 0; i < 16; i++) {
                int bx = 14 + (i % 4) * 70;
                int by = 96 + (i / 4) * 64;
                if (mx >= bx && mx < bx + 62 && my >= by && my < by + 54) {
                    char k = KEYS[i][0];
                    if (k >= '0' && k <= '9') {
                        err = 0;
                        if (fresh) { cur = 0; fresh = 0; }
                        if (cur < 999999999LL && cur > -999999999LL) {
                            cur = cur * 10 + (k - '0');
                        }
                    } else if (k == 'C') {
                        cur = 0; acc = 0; op = 0; fresh = 1; err = 0;
                    } else if (k == '+' || k == '-' || k == '*' || k == '/') {
                        acc = cur; op = k; fresh = 1; err = 0;
                    } else if (k == '=' && op != 0) {
                        if (op == '+') cur = acc + cur;
                        else if (op == '-') cur = acc - cur;
                        else if (op == '*') cur = acc * cur;
                        else if (op == '/') {
                            if (cur == 0) { err = 1; cur = 0; }
                            else cur = acc / cur;
                        }
                        op = 0; fresh = 1;
                    }
                    redraw_calc(hwnd, cur, acc, op, err);
                    break;
                }
            }
        }
    }

    ExitProcess(0);
}

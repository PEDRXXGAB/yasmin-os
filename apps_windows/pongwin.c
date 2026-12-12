#include <windows.h>

static int ball_x = 180, ball_y = 120, bdx = 7, bdy = 5;
static int pad_y = 100, ai_y = 100;
static int score_p = 0, score_ai = 0;

static void fill_box(HDC hdc, int x, int y, int w, int h, COLORREF col) {
    RECT r = { x, y, x + w, y + h };
    HBRUSH br = CreateSolidBrush(col);
    FillRect(hdc, &r, br);
    DeleteObject(br);
}

static void step_pong(void) {
    ball_x += bdx;
    ball_y += bdy;
    if (ball_y <= 34 || ball_y >= 248) bdy = -bdy;
    if (ball_x <= 26 && ball_y >= pad_y - 8 && ball_y <= pad_y + 56) {
        bdx = (bdx < 0) ? -bdx : bdx;
        score_p++;
    }
    if (ball_x >= 354 && ball_y >= ai_y - 8 && ball_y <= ai_y + 56) {
        bdx = (bdx > 0) ? -bdx : bdx;
    }
    if (ball_x < 6) { score_ai++; ball_x = 180; ball_y = 120; bdx = 7; }
    if (ball_x > 374) { score_p++; ball_x = 180; ball_y = 120; bdx = -7; }
    if (ai_y + 24 < ball_y && ai_y < 204) ai_y += 6;
    if (ai_y + 24 > ball_y && ai_y > 36) ai_y -= 6;
}

static void render_pong(HWND hwnd) {
    HDC hdc = GetDC(hwnd);
    fill_box(hdc, 0, 0, 390, 30, RGB(28, 64, 108));
    SetTextColor(hdc, RGB(255, 255, 255));
    char hdr[48] = "Pong Win32 (.EXE)  |  Voce: 0  CPU: 0";
    hdr[28] = (char)('0' + (score_p % 10));
    hdr[36] = (char)('0' + (score_ai % 10));
    TextOutA(hdc, 12, 7, hdr, 37);

    fill_box(hdc, 0, 30, 390, 236, RGB(14, 24, 38));
    fill_box(hdc, 194, 34, 2, 228, RGB(46, 86, 128));
    fill_box(hdc, 16, pad_y, 10, 52, RGB(78, 226, 148));
    fill_box(hdc, 364, ai_y, 10, 52, RGB(246, 108, 128));
    fill_box(hdc, ball_x, ball_y, 10, 10, RGB(255, 244, 156));

    fill_box(hdc, 0, 266, 390, 34, RGB(234, 242, 250));
    SetTextColor(hdc, RGB(24, 58, 96));
    TextOutA(hdc, 12, 276, "Clique na tela (cima/baixo) ou W/S para jogar!", 46);
    ReleaseDC(hwnd, hdc);
}

void WinMainCRTStartup(void) {
    HWND hwnd = CreateWindowExA(0, "STATIC", "Pong Win32 (PE32+ Nativo)", 0, 180, 90, 390, 300, 0, 0, 0, 0);
    render_pong(hwnd);
    MSG msg;
    while (GetMessageA(&msg, hwnd, 0, 0) > 0) {
        if (msg.message == WM_LBUTTONDOWN) {
            int my = (int)((msg.lParam >> 16) & 0xFFFF);
            if (my > 30 && my < 260) {
                pad_y = my - 26;
                if (pad_y < 34) pad_y = 34;
                if (pad_y > 206) pad_y = 206;
            }
            step_pong();
            render_pong(hwnd);
        } else if (msg.message == WM_CHAR) {
            char c = (char)msg.wParam;
            if ((c == 'w' || c == 'W') && pad_y > 38) pad_y -= 16;
            if ((c == 's' || c == 'S') && pad_y < 200) pad_y += 16;
            step_pong();
            render_pong(hwnd);
        }
    }
    ExitProcess(0);
}

#include <windows.h>

static COLORREF cur_color = RGB(42, 134, 232);
static const COLORREF PALETTE[6] = {
    RGB(24, 34, 48),
    RGB(232, 62, 92),
    RGB(168, 68, 224),
    RGB(42, 134, 232),
    RGB(44, 186, 108),
    RGB(246, 194, 44),
};

static void fill_box(HDC hdc, int x, int y, int w, int h, COLORREF col) {
    RECT r = { x, y, x + w, y + h };
    HBRUSH br = CreateSolidBrush(col);
    FillRect(hdc, &r, br);
    DeleteObject(br);
}

static void draw_ui(HWND hwnd) {
    HDC hdc = GetDC(hwnd);
    fill_box(hdc, 0, 0, 420, 40, RGB(32, 68, 114));
    SetTextColor(hdc, RGB(255, 255, 255));
    TextOutA(hdc, 10, 12, "WinPaint GDI32 (.EXE)", 21);

    for (int i = 0; i < 6; i++) {
        fill_box(hdc, 178 + i * 26, 8, 22, 24, PALETTE[i]);
    }
    fill_box(hdc, 344, 8, 66, 24, RGB(188, 56, 72));
    SetTextColor(hdc, RGB(255, 255, 255));
    TextOutA(hdc, 354, 13, "Limpar", 6);

    // Canvas branco com desenho inicial usando Ellipse e Rectangle GDI32!
    fill_box(hdc, 0, 40, 420, 270, RGB(252, 254, 255));
    SetTextColor(hdc, RGB(168, 68, 224));
    Ellipse(hdc, 44, 72, 148, 176);
    SetTextColor(hdc, RGB(42, 134, 232));
    Ellipse(hdc, 112, 98, 216, 202);
    SetTextColor(hdc, RGB(44, 186, 108));
    Rectangle(hdc, 244, 92, 366, 184);
    SetTextColor(hdc, RGB(24, 52, 86));
    TextOutA(hdc, 20, 278, "Clique na tela para pintar circulos GDI32! Escolha a cor acima.", 63);
    ReleaseDC(hwnd, hdc);
}

void WinMainCRTStartup(void) {
    HWND hwnd = CreateWindowExA(0, "STATIC", "WinPaint GDI32 (PE32+ Nativo)", 0, 150, 80, 420, 310, 0, 0, 0, 0);
    draw_ui(hwnd);
    MSG msg;
    while (GetMessageA(&msg, hwnd, 0, 0) > 0) {
        if (msg.message == WM_LBUTTONDOWN || msg.message == WM_MOUSEMOVE) {
            int mx = (int)(msg.lParam & 0xFFFF);
            int my = (int)((msg.lParam >> 16) & 0xFFFF);
            if (my < 40) {
                if (mx >= 344) {
                    draw_ui(hwnd);
                } else if (mx >= 178 && mx < 178 + 6 * 26) {
                    int idx = (mx - 178) / 26;
                    if (idx >= 0 && idx < 6) cur_color = PALETTE[idx];
                }
            } else if (my >= 44 && my < 272) {
                HDC hdc = GetDC(hwnd);
                SetTextColor(hdc, cur_color);
                Ellipse(hdc, mx - 10, my - 10, mx + 10, my + 10);
                ReleaseDC(hwnd, hdc);
            }
        }
    }
    ExitProcess(0);
}

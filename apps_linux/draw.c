#include <stdint.h>

static inline long sys1(long n, long a1) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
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

#define W 480
#define H 340

typedef struct {
    int kind; // 0=box, 1=oval, 2=diamond
    int x, y;
    uint32_t col;
    const char *label;
} Node;

static Node nodes[24];
static int node_count = 0;
static int cur_tool = 0;
static int cur_color_idx = 0;
static const uint32_t palette[4] = { 0x2A78D4, 0x269A58, 0xD46A28, 0x8C3EC8 };
static const char *labels[4] = { "Processo", "Decisao", "Banco DB", "Saida" };

static void fill_rect(int x, int y, int w, int h, uint32_t c) {
    sys5(501, x, y, w, h, c);
}
static void draw_text(int x, int y, const char *s, uint32_t c) {
    sys5(502, x, y, (long)s, 11, c);
}

static void init_demo(void) {
    node_count = 4;
    nodes[0] = (Node){ 0, 48, 86, 0x2A78D4, "Inicio" };
    nodes[1] = (Node){ 2, 198, 86, 0xD46A28, "Valida?" };
    nodes[2] = (Node){ 0, 344, 86, 0x269A58, "Sucesso" };
    nodes[3] = (Node){ 1, 198, 214, 0x8C3EC8, "Log C:\\" };
}

static void draw_line_hv(int x1, int y1, int x2, int y2, uint32_t col) {
    if (x1 == x2) {
        int a = y1 < y2 ? y1 : y2;
        int b = y1 > y2 ? y1 : y2;
        fill_rect(x1, a, 2, b - a + 2, col);
    } else {
        int a = x1 < x2 ? x1 : x2;
        int b = x1 > x2 ? x1 : x2;
        fill_rect(a, y1, b - a + 2, 2, col);
    }
}

static void render(void) {
    // Fundo branco com grade suave de engenharia
    fill_rect(0, 0, W, H, 0xF7FAFE);
    for (int gx = 16; gx < W; gx += 24) fill_rect(gx, 42, 1, H - 64, 0xE2ECF6);
    for (int gy = 54; gy < H - 22; gy += 24) fill_rect(0, gy, W, 1, 0xE2ECF6);

    // Barra de ferramentas Aero
    fill_rect(0, 0, W, 40, 0x1E4C86);
    draw_text(10, 13, "Yasmin Draw", 0xFFFFFF);

    const char *tools[3] = { "Caixa", "Oval", "Losango" };
    for (int i = 0; i < 3; i++) {
        int bx = 112 + i * 68;
        fill_rect(bx, 8, 62, 24, cur_tool == i ? 0x4EA4F6 : 0x2C64A6);
        draw_text(bx + 8, 14, tools[i], 0xFFFFFF);
    }
    for (int c = 0; c < 4; c++) {
        int cx = 322 + c * 22;
        fill_rect(cx, 10, 18, 20, cur_color_idx == c ? 0xFFFFFF : 0x16345C);
        fill_rect(cx + 2, 12, 14, 16, palette[c]);
    }
    fill_rect(414, 8, 56, 24, 0xB83C46);
    draw_text(422, 14, "Limpar", 0xFFFFFF);

    // Conectores entre nos sequenciais
    for (int i = 0; i + 1 < node_count; i++) {
        int x1 = nodes[i].x + 48, y1 = nodes[i].y + 22;
        int x2 = nodes[i + 1].x + 48, y2 = nodes[i + 1].y + 22;
        int mx = (x1 + x2) / 2;
        draw_line_hv(x1, y1, mx, y1, 0x3C6088);
        draw_line_hv(mx, y1, mx, y2, 0x3C6088);
        draw_line_hv(mx, y2, x2, y2, 0x3C6088);
    }

    // Desenha os nos do fluxograma
    for (int i = 0; i < node_count; i++) {
        int nx = nodes[i].x, ny = nodes[i].y;
        uint32_t col = nodes[i].col;
        fill_rect(nx + 3, ny + 3, 96, 44, 0xC8D6E6);
        if (nodes[i].kind == 0) {
            fill_rect(nx, ny, 96, 44, col);
            fill_rect(nx + 2, ny + 2, 92, 40, 0xFFFFFF);
            fill_rect(nx + 2, ny + 2, 92, 10, col);
        } else if (nodes[i].kind == 1) {
            fill_rect(nx + 8, ny, 80, 44, col);
            fill_rect(nx, ny + 8, 96, 28, col);
            fill_rect(nx + 10, ny + 4, 76, 36, 0xFFFFFF);
            fill_rect(nx + 4, ny + 10, 88, 24, 0xFFFFFF);
        } else {
            for (int d = 0; d < 22; d++) {
                int hw = (d * 48) / 22;
                fill_rect(nx + 48 - hw, ny + d, hw * 2, 1, col);
                fill_rect(nx + 48 - hw, ny + 43 - d, hw * 2, 1, col);
            }
            for (int d = 4; d < 20; d++) {
                int hw = ((d - 3) * 40) / 17;
                fill_rect(nx + 48 - hw, ny + d, hw * 2, 1, 0xFFFFFF);
                fill_rect(nx + 48 - hw, ny + 43 - d, hw * 2, 1, 0xFFFFFF);
            }
        }
        draw_text(nx + 16, ny + 18, nodes[i].label, 0x163458);
    }

    fill_rect(0, H - 22, W, 22, 0xDCE8F4);
    draw_text(10, H - 16, "Clique na grade para adicionar formas e conectar o fluxograma!", 0x204268);
    sys1(503, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Draw - Fluxogramas & Diagramas", W, H);
    init_demo();
    render();

    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty <= 0) break;
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 40) {
                if (mx >= 112 && mx < 174) cur_tool = 0;
                else if (mx >= 180 && mx < 242) cur_tool = 1;
                else if (mx >= 248 && mx < 310) cur_tool = 2;
                else if (mx >= 322 && mx < 410) cur_color_idx = (mx - 322) / 22;
                else if (mx >= 414) { node_count = 0; }
            } else if (my < H - 24 && node_count < 24) {
                int nx = mx - 48;
                int ny = my - 22;
                if (nx < 8) nx = 8;
                if (nx > W - 104) nx = W - 104;
                if (ny < 46) ny = 46;
                if (ny > H - 72) ny = H - 72;
                nodes[node_count] = (Node){ cur_tool, nx, ny, palette[cur_color_idx], labels[node_count % 4] };
                node_count++;
            }
            render();
        }
    }
    sys1(60, 0);
}

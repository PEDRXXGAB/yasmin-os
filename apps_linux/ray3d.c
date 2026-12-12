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

#define W 420
#define H 300
#define VIEW_H 248

// Mapa 8x8 estilo Wolfenstein 3D (1=Parede Azul, 2=Parede Roxa, 3=Parede Verde)
static const uint8_t MAP[8][8] = {
    {1,1,1,1,1,1,1,1},
    {1,0,0,0,0,0,2,1},
    {1,0,2,0,0,0,0,1},
    {1,0,2,0,3,3,0,1},
    {1,0,0,0,0,0,0,1},
    {1,0,3,0,0,2,0,1},
    {1,0,0,0,0,0,0,1},
    {1,1,1,1,1,1,1,1},
};

// Tabela de seno inteiro * 256 (0..63 cobrindo 0..360 graus)
static const int16_t SIN64[64] = {
     0, 25, 50, 74, 98,121,142,162,181,198,213,226,237,245,251,255,
   256,255,251,245,237,226,213,198,181,162,142,121, 98, 74, 50, 25,
     0,-25,-50,-74,-98,-121,-142,-162,-181,-198,-213,-226,-237,-245,-251,-255,
  -256,-255,-251,-245,-237,-226,-213,-198,-181,-162,-142,-121,-98,-74,-50,-25
};

static int px = 384; // 1.5 * 256
static int py = 384;
static int pa = 6;   // angulo 0..63

static int isin(int a) { return SIN64[a & 63]; }
static int icos(int a) { return SIN64[(a + 16) & 63]; }

static void render_3d(void) {
    // Ceu e Chao
    sys5(501, 0, 0, W, VIEW_H / 2, 0x1E3654);
    sys5(501, 0, VIEW_H / 2, W, VIEW_H / 2, 0x262C34);

    // 70 colunas de raios (6px cada = 420px)
    int cols = 70;
    for (int col = 0; col < cols; col++) {
        int ray_a = (pa - 7 + (col * 14) / cols) & 63;
        int dx = icos(ray_a) / 16;
        int dy = isin(ray_a) / 16;
        if (dx == 0 && dy == 0) dx = 1;

        int rx = px, ry = py;
        int dist = 1;
        uint8_t hit = 0;
        for (int step = 1; step < 96; step++) {
            rx += dx;
            ry += dy;
            int mx = rx >> 8;
            int my = ry >> 8;
            if (mx < 0 || mx >= 8 || my < 0 || my >= 8) { hit = 1; dist = step; break; }
            if (MAP[my][mx] != 0) { hit = MAP[my][mx]; dist = step; break; }
        }
        int wall_h = (VIEW_H * 10) / (dist + 2);
        if (wall_h > VIEW_H) wall_h = VIEW_H;
        int top = (VIEW_H - wall_h) / 2;

        // Sombreamento por distancia
        int shade = 255 - (dist * 2);
        if (shade < 60) shade = 60;
        uint32_t r = 0, g = 0, b = 0;
        if (hit == 1) { r = (uint32_t)(shade * 50 / 255); g = (uint32_t)(shade * 150 / 255); b = (uint32_t)shade; }
        else if (hit == 2) { r = (uint32_t)(shade * 195 / 255); g = (uint32_t)(shade * 70 / 255); b = (uint32_t)shade; }
        else { r = (uint32_t)(shade * 55 / 255); g = (uint32_t)shade; b = (uint32_t)(shade * 125 / 255); }
        uint32_t col_rgb = (r << 16) | (g << 8) | b;
        sys5(501, col * 6, top, 6, wall_h, col_rgb);
    }

    // Minimapa 2D no canto superior esquerdo
    for (int y = 0; y < 8; y++) {
        for (int x = 0; x < 8; x++) {
            uint32_t mc = MAP[y][x] ? 0x62A8E8 : 0x101A26;
            sys5(501, 8 + x * 8, 8 + y * 8, 7, 7, mc);
        }
    }
    sys5(501, 8 + (px >> 8) * 8 + 2, 8 + (py >> 8) * 8 + 2, 4, 4, 0xFF5252);

    // Rodape controles
    sys5(501, 0, VIEW_H, W, H - VIEW_H, 0xDCEAF8);
    sys5(502, 12, VIEW_H + 16, (long)"Yasmin 3D Raycaster  |  WASD ou:", 11, 0x183A5C);
    const char *btns[4] = { "<", "^", "v", ">" };
    for (int i = 0; i < 4; i++) {
        int bx = 232 + i * 44;
        sys5(501, bx, VIEW_H + 10, 38, 32, 0x4678A8);
        sys5(501, bx + 1, VIEW_H + 11, 36, 30, 0xFFFFFF);
        sys5(502, bx + 14, VIEW_H + 19, (long)btns[i], 13, 0x14385A);
    }
    sys3(503, 0, 0, 0);
}

static void move_player(int dir) {
    int nx = px + (icos(pa) * dir) / 4;
    int ny = py + (isin(pa) * dir) / 4;
    if (MAP[ny >> 8][nx >> 8] == 0) { px = nx; py = ny; }
}

void _start(void) {
    sys3(500, (long)"Yasmin 3D Raycaster (Wolfenstein ELF64)", W, H);
    render_3d();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my >= VIEW_H) {
                if (mx >= 232 && mx < 270) pa = (pa - 2) & 63;
                else if (mx >= 276 && mx < 314) move_player(1);
                else if (mx >= 320 && mx < 358) move_player(-1);
                else if (mx >= 364 && mx < 402) pa = (pa + 2) & 63;
                render_3d();
            }
        } else if (ev[0] == 3) {
            char c = (char)ev[1];
            if (c == 'a' || c == 'A') pa = (pa - 2) & 63;
            else if (c == 'd' || c == 'D') pa = (pa + 2) & 63;
            else if (c == 'w' || c == 'W') move_player(1);
            else if (c == 's' || c == 'S') move_player(-1);
            render_3d();
        }
    }
    sys1(231, 0);
}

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

#define W 460
#define H 330
#define CW 100
#define CH 64

static uint32_t img[CW * CH];
static int brightness = 0;
static int filter_mode = 0; // 0=Normal, 1=Sepia, 2=P&B, 3=Invert

static void fill_rect(int x, int y, int w, int h, uint32_t c) {
    sys5(501, x, y, w, h, c);
}
static void draw_text(int x, int y, const char *s, uint32_t c) {
    sys5(502, x, y, (long)s, 11, c);
}

static int clamp255(int v) { return v < 0 ? 0 : (v > 255 ? 255 : v); }

static void generate_photo(void) {
    for (int y = 0; y < CH; y++) {
        for (int x = 0; x < CW; x++) {
            int r, g, b;
            if (y < 38) {
                // Ceu por do sol Vista
                r = 36 + (y * 180) / 38;
                g = 84 + (y * 90) / 38;
                b = 186 - (y * 80) / 38;
                int dx = x - 72, dy = y - 16;
                if (dx * dx + dy * dy < 64) { r = 255; g = 236; b = 140; }
            } else if (y < 48) {
                // Montanhas
                int mh = 38 + ((x * 7) % 9);
                if (y >= mh) { r = 46; g = 74; b = 112; }
                else { r = 216; g = 172; b = 108; }
            } else {
                // Lago com reflexo
                r = 26 + ((x + y) & 7) * 6;
                g = 96 + (y - 48) * 3;
                b = 162;
            }
            img[y * CW + x] = ((uint32_t)r << 16) | ((uint32_t)g << 8) | (uint32_t)b;
        }
    }
    brightness = 0;
    filter_mode = 0;
}

static uint32_t apply_fx(uint32_t px) {
    int r = (int)((px >> 16) & 0xFF) + brightness;
    int g = (int)((px >> 8) & 0xFF) + brightness;
    int b = (int)(px & 0xFF) + brightness;
    r = clamp255(r); g = clamp255(g); b = clamp255(b);
    if (filter_mode == 1) {
        int sr = clamp255((r * 39 + g * 76 + b * 19) / 100);
        int sg = clamp255((r * 35 + g * 68 + b * 17) / 100);
        int sb = clamp255((r * 27 + g * 53 + b * 13) / 100);
        r = sr; g = sg; b = sb;
    } else if (filter_mode == 2) {
        int lum = (r * 30 + g * 59 + b * 11) / 100;
        r = g = b = lum;
    } else if (filter_mode == 3) {
        r = 255 - r; g = 255 - g; b = 255 - b;
    }
    return ((uint32_t)r << 16) | ((uint32_t)g << 8) | (uint32_t)b;
}

static void render(void) {
    fill_rect(0, 0, W, H, 0x1C2430);
    fill_rect(0, 0, W, 38, 0x263448);
    draw_text(10, 12, "PhotoEdit Pro", 0x9CE0FF);

    const char *btns[6] = { "Brilho+", "Brilho-", "Sepia", "P&B", "Invert", "Reset" };
    for (int i = 0; i < 6; i++) {
        int bx = 114 + i * 56;
        fill_rect(bx, 7, 52, 24, (i == filter_mode + 1 && filter_mode > 0) ? 0x3C8CE6 : 0x3A4E6C);
        draw_text(bx + 5, 13, btns[i], 0xFFFFFF);
    }

    // Desenha a foto escalada 4x (400x256)
    int ox = 30, oy = 46;
    fill_rect(ox - 2, oy - 2, CW * 4 + 4, CH * 4 + 4, 0x526A88);
    for (int y = 0; y < CH; y++) {
        for (int x = 0; x < CW; x++) {
            fill_rect(ox + x * 4, oy + y * 4, 4, 4, apply_fx(img[y * CW + x]));
        }
    }

    draw_text(14, H - 18, "Aplique filtros em tempo real ou clique na foto para pintar!", 0xC8DCF2);
    sys1(503, 0);
}

void _start(void) {
    sys3(500, (long)"Editor de Fotos Pro (Yasmin Studio)", W, H);
    generate_photo();
    render();

    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty <= 0) break;
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 38) {
                int idx = (mx - 114) / 56;
                if (idx == 0) brightness += 20;
                else if (idx == 1) brightness -= 20;
                else if (idx == 2) filter_mode = 1;
                else if (idx == 3) filter_mode = 2;
                else if (idx == 4) filter_mode = 3;
                else if (idx == 5) generate_photo();
            } else if (mx >= 30 && mx < 430 && my >= 46 && my < 302) {
                int px = (mx - 30) / 4;
                int py = (my - 46) / 4;
                for (int dy = -1; dy <= 1; dy++) {
                    for (int dx = -1; dx <= 1; dx++) {
                        int nx = px + dx, ny = py + dy;
                        if (nx >= 0 && nx < CW && ny >= 0 && ny < CH) {
                            img[ny * CW + nx] = 0xFFE650;
                        }
                    }
                }
            }
            render();
        }
    }
    sys1(60, 0);
}

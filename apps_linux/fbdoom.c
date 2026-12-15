#include <fcntl.h>
#include <linux/fb.h>
#include <linux/input.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <unistd.h>

#define W 320
#define H 200
#define VH 164

static uint32_t fb_buf[W * H];

static const uint8_t MAP[8][8] = {
    {1,1,1,1,1,1,1,1},
    {1,0,0,0,0,2,0,1},
    {1,0,3,0,0,2,0,1},
    {1,0,0,0,0,0,0,1},
    {1,2,0,0,3,0,0,1},
    {1,0,0,0,0,0,2,1},
    {1,0,0,0,0,0,0,1},
    {1,1,1,1,1,1,1,1},
};

static const int16_t SIN64[64] = {
     0, 25, 50, 74, 98,121,142,162,181,198,213,226,237,245,251,255,
   256,255,251,245,237,226,213,198,181,162,142,121, 98, 74, 50, 25,
     0,-25,-50,-74,-98,-121,-142,-162,-181,-198,-213,-226,-237,-245,-251,-255,
  -256,-255,-251,-245,-237,-226,-213,-198,-181,-162,-142,-121,-98,-74,-50,-25
};

static int isin(int a) { return SIN64[a & 63]; }
static int icos(int a) { return SIN64[(a + 16) & 63]; }

static void fill_r(int x, int y, int rw, int rh, uint32_t c) {
    for (int yy = y; yy < y + rh; yy++) {
        if (yy < 0 || yy >= H) continue;
        for (int xx = x; xx < x + rw; xx++) {
            if (xx >= 0 && xx < W) fb_buf[yy * W + xx] = c;
        }
    }
}

int main(void) {
    int fb = open("/dev/fb0", O_RDWR);
    int kbd = open("/dev/input/event0", O_RDONLY);
    if (fb < 0) {
        printf("[FBDOOM] Erro ao abrir /dev/fb0\n");
        return 1;
    }
    struct fb_var_screeninfo vi;
    if (ioctl(fb, FBIOGET_VSCREENINFO, &vi) == 0) {
        printf("[FBDOOM glibc] /dev/fb0 %ux%u @ %ubpp | /dev/input/event0 fd=%d\n", vi.xres, vi.yres, vi.bits_per_pixel, kbd);
        fflush(stdout);
    }

    int px = 384, py = 384, pa = 6;
    int flash = 0;

    for (int frame = 0; frame < 400; frame++) {
        if (kbd >= 0) {
            struct input_event ev;
            if (read(kbd, &ev, sizeof(ev)) == (ssize_t)sizeof(ev) && ev.type == EV_KEY && ev.value == 1) {
                if (ev.code == KEY_ESC) break;
                if (ev.code == KEY_A) pa = (pa - 2) & 63;
                if (ev.code == KEY_D) pa = (pa + 2) & 63;
                if (ev.code == KEY_W) {
                    int nx = px + icos(pa) / 4, ny = py + isin(pa) / 4;
                    if (MAP[ny >> 8][nx >> 8] == 0) { px = nx; py = ny; }
                }
                if (ev.code == KEY_S) {
                    int nx = px - icos(pa) / 4, ny = py - isin(pa) / 4;
                    if (MAP[ny >> 8][nx >> 8] == 0) { px = nx; py = ny; }
                }
                if (ev.code == KEY_SPACE) flash = 4;
            }
        }
        // Giro suave automatico de demonstracao nos primeiros frames
        if (frame < 40 && (frame % 4) == 0) pa = (pa + 1) & 63;

        // Teto vermelho-escuro e chao cinza estilo DOOM
        fill_r(0, 0, W, VH / 2, 0x281014);
        fill_r(0, VH / 2, W, VH / 2, 0x383434);

        for (int col = 0; col < 80; col++) {
            int ray_a = (pa - 8 + (col * 16) / 80) & 63;
            int dx = icos(ray_a) / 16, dy = isin(ray_a) / 16;
            if (dx == 0 && dy == 0) dx = 1;
            int rx = px, ry = py, dist = 1, hit = 1;
            for (int st = 1; st < 96; st++) {
                rx += dx; ry += dy;
                int mx = rx >> 8, my = ry >> 8;
                if (mx < 0 || mx >= 8 || my < 0 || my >= 8) { dist = st; break; }
                if (MAP[my][mx] != 0) { hit = MAP[my][mx]; dist = st; break; }
            }
            int wh = (VH * 9) / (dist + 2);
            if (wh > VH) wh = VH;
            int top = (VH - wh) / 2;
            int sh = 250 - dist * 2;
            if (sh < 55) sh = 55;
            uint32_t r = (hit == 1) ? (uint32_t)sh : (uint32_t)(sh / 3);
            uint32_t g = (hit == 3) ? (uint32_t)sh : (uint32_t)(sh / 3);
            uint32_t b = (hit == 2) ? (uint32_t)sh : (uint32_t)(sh / 4);
            fill_r(col * 4, top, 4, wh, (r << 16) | (g << 8) | b);
        }

        // Arma centralizada estilo DOOM + clarão de tiro
        if (flash > 0) {
            fill_r(W / 2 - 14, VH - 54, 28, 18, 0xFFE84A);
            flash--;
        }
        fill_r(W / 2 - 10, VH - 40, 20, 40, 0x4A4E58);
        fill_r(W / 2 - 16, VH - 20, 32, 20, 0x2E323A);

        // HUD inferior estilo DOOM (Vida / Municao / Escudo)
        fill_r(0, VH, W, H - VH, 0x484440);
        fill_r(8, VH + 6, 92, 24, 0x221E1C);
        fill_r(14, VH + 12, 76, 12, 0xD83232); // Barra de vida 100%
        fill_r(114, VH + 6, 92, 24, 0x221E1C);
        fill_r(120, VH + 12, 64, 12, 0xE6B838); // Municao
        fill_r(220, VH + 6, 92, 24, 0x221E1C);
        fill_r(226, VH + 12, 80, 12, 0x3898E8); // Escudo

        lseek(fb, 0, SEEK_SET);
        ssize_t nw = write(fb, fb_buf, sizeof(fb_buf));
        (void)nw;
        usleep(45000);
    }
    if (kbd >= 0) close(kbd);
    close(fb);
    return 0;
}

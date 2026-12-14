#include <stdint.h>

static inline long sys1(long n, long a1) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1) : "rcx", "r11", "memory");
    return ret;
}

static inline long sys3(long n, long a1, long a2, long a3) {
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory");
    return ret;
}

static inline long sys5(long n, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a4;
    register long r8 __asm__("r8") = a5;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
    return ret;
}

static const uint32_t PALETTE[7] = {
    0x6A1B9A, // Roxo Yasmin
    0xF06292, // Rosa
    0x1E88E5, // Azul Aero
    0x2E7D32, // Verde Esmeralda
    0xEF6C00, // Laranja Vista
    0x18222C, // Preto
    0xFFFFFF  // Borracha (Branco)
};

#define CW 152
#define CH 104
static uint32_t pix[CW * CH];
static uint8_t bmp_buf[54 + CW * CH * 3];
static char status_msg[48] = "Paint v2 - Desenhe ou salve BMP";

static void put_le16(uint8_t *p, uint16_t v) { p[0] = v & 0xFF; p[1] = v >> 8; }
static void put_le32(uint8_t *p, uint32_t v) {
    p[0] = v & 0xFF; p[1] = (v >> 8) & 0xFF; p[2] = (v >> 16) & 0xFF; p[3] = v >> 24;
}

static void save_bmp(void) {
    uint32_t img_sz = CW * CH * 3;
    uint32_t fsz = 54 + img_sz;
    for (int i = 0; i < 54; i++) bmp_buf[i] = 0;
    bmp_buf[0] = 'B'; bmp_buf[1] = 'M';
    put_le32(&bmp_buf[2], fsz);
    put_le32(&bmp_buf[10], 54);
    put_le32(&bmp_buf[14], 40);
    put_le32(&bmp_buf[18], CW);
    put_le32(&bmp_buf[22], CH);
    put_le16(&bmp_buf[26], 1);
    put_le16(&bmp_buf[28], 24);
    put_le32(&bmp_buf[34], img_sz);

    uint32_t o = 54;
    for (int y = CH - 1; y >= 0; y--) {
        for (int x = 0; x < CW; x++) {
            uint32_t c = pix[y * CW + x];
            bmp_buf[o++] = (uint8_t)(c & 0xFF);
            bmp_buf[o++] = (uint8_t)((c >> 8) & 0xFF);
            bmp_buf[o++] = (uint8_t)((c >> 16) & 0xFF);
        }
    }
    char path[256];
    if (sys3(531, 2, (long)path, sizeof(path)) < 0) return;
    long fd = sys3(2, (long)path, 0x241, 0644);
    if (fd >= 0) {
        uint32_t written = 0;
        while (written < fsz) {
            long n = sys3(1, fd, (long)(bmp_buf + written), fsz - written);
            if (n <= 0) break;
            written += (uint32_t)n;
        }
        long closed = sys1(3, fd);
        const char *ok = written == fsz && closed >= 0 ? "BMP salvo" : "Falha ao gravar BMP";

        int i = 0; while (ok[i]) { status_msg[i] = ok[i]; i++; } status_msg[i] = 0;
    } else {
        const char *er = "Erro ao salvar DESENHO.BMP";
        int i = 0; while (er[i]) { status_msg[i] = er[i]; i++; } status_msg[i] = 0;
    }
}

static void draw_toolbar(int active_idx) {
    sys5(501, 0, 0, 460, 44, 0xDCEAF6);
    sys5(501, 0, 44, 460, 1, 0x9EBAD2);
    for (int i = 0; i < 7; i++) {
        int x = 10 + i * 36;
        uint32_t border = (i == active_idx) ? 0x111111 : 0x8CA6BE;
        sys5(501, x - 2, 7, 30, 30, border);
        sys5(501, x, 9, 26, 26, PALETTE[i]);
    }
    // Botao Limpar
    sys5(501, 272, 8, 78, 28, 0x5A8AB4);
    sys5(501, 273, 9, 76, 26, 0xF2F8FD);
    sys5(502, 286, 15, (long)"Limpar", 13, 0x183856);
    // Botao Salvar BMP
    sys5(501, 356, 8, 94, 28, 0x2A7A4E);
    sys5(501, 357, 9, 92, 26, 0xE2F7EC);
    sys5(502, 366, 15, (long)"Salvar BMP", 12, 0x124C2C);
    // Status bar inferior
    sys5(501, 0, 340, 460, 20, 0xEAF2FA);
    sys5(502, 10, 344, (long)status_msg, 11, 0x1E466C);
}

static void clear_canvas(int active_idx) {
    for (int i = 0; i < CW * CH; i++) pix[i] = 0xFFFFFF;
    sys5(501, 0, 45, 460, 295, 0xFFFFFF);
    draw_toolbar(active_idx);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Paint v2 (Salvar .BMP)", 460, 360);

    int color_idx = 0;
    clear_canvas(color_idx);

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        uint32_t ty = ev[0];
        int mx = (int)ev[1];
        int my = (int)ev[2];

        if (ty == 1 && my < 44) {
            for (int i = 0; i < 7; i++) {
                int bx = 10 + i * 36;
                if (mx >= bx && mx < bx + 28) {
                    color_idx = i;
                    draw_toolbar(color_idx);
                    sys3(503, 0, 0, 0);
                }
            }
            if (mx >= 272 && mx < 350) {
                clear_canvas(color_idx);
            } else if (mx >= 356 && mx < 450) {
                save_bmp();
                draw_toolbar(color_idx);
                sys3(503, 0, 0, 0);
            }
        } else if ((ty == 1 || ty == 2) && my >= 48 && my < 336) {
            uint32_t col = PALETTE[color_idx];
            sys5(501, mx - 4, my - 4, 9, 9, col);
            int cx = (mx * CW) / 460;
            int cy = ((my - 45) * CH) / 295;
            for (int dy = -1; dy <= 1; dy++) {
                for (int dx = -1; dx <= 1; dx++) {
                    int px = cx + dx, py = cy + dy;
                    if (px >= 0 && px < CW && py >= 0 && py < CH) pix[py * CW + px] = col;
                }
            }
            sys3(503, 0, 0, 0);
        }
    }

    sys1(231, 0);
}

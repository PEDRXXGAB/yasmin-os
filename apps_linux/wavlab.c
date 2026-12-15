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

#define W 430
#define H 296

static int wave_type = 0; // 0=Senoidal, 1=Quadrada, 2=Serra
static int freq_hz = 523;
static int phase = 0;
static const char *saved_msg = "Clique em Tocar AC'97 ou escolha a forma de onda";

static const int8_t SIN32[32] = {
     0, 12, 23, 33, 42, 49, 55, 58, 60, 58, 55, 49, 42, 33, 23, 12,
     0,-12,-23,-33,-42,-49,-55,-58,-60,-58,-55,-49,-42,-33,-23,-12
};

static void render(void) {
    sys5(501, 0, 0, W, H, 0x0E1622);
    sys5(501, 0, 0, W, 38, 0x1E3C66);
    sys5(502, 14, 11, (long)"Yasmin WAVLab  |  Osciloscopio & Audio AC'97", 12, 0xFFFFFF);

    // Tela do Osciloscopio
    int ox = 16, oy = 50, ow = W - 32, oh = 136;
    sys5(501, ox, oy, ow, oh, 0x061018);
    sys5(501, ox, oy + oh / 2, ow, 1, 0x1A384A);

    int step_div = (freq_hz <= 440) ? 4 : (freq_hz <= 523 ? 3 : 2);
    for (int x = 0; x < ow; x += 2) {
        int p = ((x / step_div) + phase) & 31;
        int val = 0;
        if (wave_type == 0) val = SIN32[p];
        else if (wave_type == 1) val = (p < 16) ? 48 : -48;
        else val = (p * 3) - 48;
        int py = oy + oh / 2 - val;
        uint32_t col = (wave_type == 0) ? 0x42F59E : (wave_type == 1 ? 0x42C8FF : 0xFF70B8);
        sys5(501, ox + x, py, 3, 3, col);
    }

    // Botoes de forma de onda
    const char *wlbl[3] = { "Senoidal", "Quadrada", "Serra" };
    for (int i = 0; i < 3; i++) {
        sys5(501, 16 + i * 96, 200, 88, 26, (wave_type == i) ? 0x3A88D8 : 0x243852);
        sys5(502, 28 + i * 96, 206, (long)wlbl[i], 11, 0xFFFFFF);
    }

    // Botao Tocar AC'97
    sys5(501, 308, 200, 106, 26, 0x2EA85C);
    sys5(502, 320, 206, (long)"> Tocar AC'97", 11, 0xFFFFFF);

    // Botoes de frequencia
    const char *flbl[4] = { "440Hz", "523Hz", "660Hz", "880Hz" };
    const int fval[4] = { 440, 523, 660, 880 };
    for (int i = 0; i < 4; i++) {
        sys5(501, 16 + i * 74, 236, 66, 24, (freq_hz == fval[i]) ? 0x9B38C8 : 0x243852);
        sys5(502, 28 + i * 74, 241, (long)flbl[i], 11, 0xFFFFFF);
    }

    sys5(502, 16, 272, (long)saved_msg, 11, 0x9CC8EC);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin WAVLab Osciloscopio", W, H);
    render();
    uint32_t ev[3];
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) sys1(231, 0);
        if (r > 0 && ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my >= 200 && my <= 226) {
                if (mx >= 16 && mx < 104) wave_type = 0;
                else if (mx >= 112 && mx < 200) wave_type = 1;
                else if (mx >= 208 && mx < 296) wave_type = 2;
                else if (mx >= 308) {
                    sys2(516, freq_hz, 160);
                    saved_msg = "Nota reproduzida via Intel AC'97 DMA!";
                }
            } else if (my >= 236 && my <= 260) {
                const int fval[4] = { 440, 523, 660, 880 };
                int idx = (mx - 16) / 74;
                if (idx >= 0 && idx < 4) {
                    freq_hz = fval[idx];
                    sys2(516, freq_hz, 90);
                }
            }
        }
        phase = (phase + 1) & 31;
        render();
        sys1(505, 45);
    }
}

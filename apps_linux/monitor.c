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

static void u32_to_str(uint32_t v, char *out) {
    char tmp[16];
    int i = 0, p = 0;
    if (v == 0) { out[0] = '0'; out[1] = 0; return; }
    while (v > 0 && i < 12) { tmp[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) out[p++] = tmp[--i];
    out[p] = 0;
}

static void append_str(char *dst, const char *src) {
    int p = 0;
    while (dst[p]) p++;
    int i = 0;
    while (src[i]) dst[p++] = src[i++];
    dst[p] = 0;
}

#define W 320
#define H 236
#define SAMPLES 54

__asm__(
    ".global _start\n"
    "_start:\n"
    "    andq $-16, %rsp\n"
    "    call monitor_main\n"
);

void monitor_main(void) {
    sys3(500, (long)"Gerenciador de Tarefas (Ring 3)", W, H);

    uint32_t hist[SAMPLES];
    for (int i = 0; i < SAMPLES; i++) hist[i] = 8;

    uint32_t pid = (uint32_t)sys1(39, 0);
    uint32_t frame = 0;

    for (;;) {
        uint32_t ev[3];
        long poll = sys1(507, (long)ev);
        if (poll < 0) break;

        uint32_t info[4] = {0, 0, 0, 0}; // [cpu_pct, ram_mb, procs, ticks]
        sys1(506, (long)info);

        // Desloca historico e adiciona pulso ao vivo estilo Task Manager do Windows Vista!
        for (int i = 0; i < SAMPLES - 1; i++) hist[i] = hist[i + 1];
        uint32_t wave = ((frame * 13 + (frame % 7) * 9) % 28) + 6;
        uint32_t val = info[0] + wave;
        if (val > 96) val = 96;
        hist[SAMPLES - 1] = val;
        frame++;

        // Fundo estilo Windows Vista Task Manager
        sys5(501, 0, 0, W, H, 0xEDF4FA);
        sys5(501, 0, 0, W, 34, 0x163A56);
        sys5(502, 12, 8, (long)"Desempenho SMP & Processos CR3", 14, 0xE8F8FF);

        // Osciloscopio escuro clássico do Windows Vista (grade verde-esmeralda!)
        int gx = 12, gy = 44, gw = 296, gh = 114;
        sys5(501, gx - 1, gy - 1, gw + 2, gh + 2, 0x567894);
        sys5(501, gx, gy, gw, gh, 0x071510);

        for (int y = gy + 18; y < gy + gh; y += 22) {
            sys5(501, gx + 1, y, gw - 2, 1, 0x123828);
        }
        int grid_shift = (int)((frame * 4) % 22);
        for (int x = gx + 22 - grid_shift; x < gx + gw - 1; x += 22) {
            if (x > gx) sys5(501, x, gy + 1, 1, gh - 2, 0x123828);
        }

        // Barras luminosas ao vivo no grafico
        int bar_step = gw / SAMPLES;
        for (int i = 0; i < SAMPLES; i++) {
            int bh = (int)((hist[i] * (uint32_t)(gh - 12)) / 100);
            if (bh < 3) bh = 3;
            int bx = gx + 4 + i * bar_step;
            int by = gy + gh - 3 - bh;
            sys5(501, bx, by, bar_step - 1, bh, 0x1B6E42);
            sys5(501, bx, by, bar_step - 1, 3, 0x5CFF9D);
        }

        // Cards inferiores com metricas reais do kernel
        sys5(501, 12, 168, 144, 56, 0xAEC6DC);
        sys5(501, 13, 169, 142, 54, 0xFFFFFF);
        sys5(501, 164, 168, 144, 56, 0xAEC6DC);
        sys5(501, 165, 169, 142, 54, 0xFFFFFF);

        char l1[48] = "CPU: ";
        char num[16];
        u32_to_str(info[0], num); append_str(l1, num); append_str(l1, "%  |  RAM: ");
        u32_to_str(info[1], num); append_str(l1, num); append_str(l1, " MB");
        sys5(502, 20, 177, (long)l1, 13, 0x12385A);

        char l2[48] = "PID Monitor: ";
        u32_to_str(pid, num); append_str(l2, num);
        sys5(502, 20, 198, (long)l2, 12, 0x2E7D32);

        char r1[48] = "Tarefas Ativas: ";
        u32_to_str(info[2], num); append_str(r1, num);
        sys5(502, 173, 177, (long)r1, 13, 0x6A1B9A);

        char r2[48] = "Ticks APIC: ";
        u32_to_str(info[3], num); append_str(r2, num);
        sys5(502, 173, 198, (long)r2, 12, 0x3C5A72);

        sys3(503, 0, 0, 0);
        sys1(505, 80); // Dorme 80ms cedendo CPU aos outros apps Ring 3!
    }

    sys1(231, 0);
}

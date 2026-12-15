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

#define W 452
#define H 304

static const char *LOG_INIT[4] = {
    "* Conectado a irc.yasmin.local:6667",
    "* Entrou no canal #yasmin-os",
    "<YasminBot> Bem-vindo ao Chat IRC do Yasmin OS v9.0!",
    "<LinuxUser> /dev/fb0 e Win32 GDI32 rodando super lisos!",
};

static const char *EXTRA_MSGS[3] = {
    "<Pedro> Ola galera do canal #yasmin-os!",
    "<YasminBot> Pong! Latencia TCP local < 1ms (Intel e1000e)",
    "<Pedro> Testando Yasmin IRC Client em Ring 3!",
};

static int extra_count = 0;

static void render(void) {
    sys5(501, 0, 0, W, H, 0xEDF4FC);
    sys5(501, 0, 0, W, 38, 0x224E84);
    sys5(502, 14, 11, (long)"Yasmin IRC Client (mIRC Vista)  |  Canal #yasmin-os", 12, 0xFFFFFF);

    // Area principal de chat
    sys5(501, 10, 48, 322, 206, 0xFFFFFF);
    int y = 58;
    for (int i = 0; i < 4; i++) {
        uint32_t c = (i < 2) ? 0x26824A : 0x1A385C;
        sys5(502, 18, y, (long)LOG_INIT[i], 11, c);
        y += 20;
    }
    for (int i = 0; i < extra_count && i < 3; i++) {
        sys5(502, 18, y, (long)EXTRA_MSGS[i], 11, (i == 1) ? 0x7A2CA8 : 0x1656A4);
        y += 20;
    }

    // Lista de usuarios a direita
    sys5(501, 340, 48, 102, 206, 0xDCE8F6);
    sys5(502, 348, 56, (long)"Usuarios (3)", 11, 0x1E4674);
    sys5(502, 348, 78, (long)"@Pedro", 11, 0x186E3C);
    sys5(502, 348, 98, (long)"+YasminBot", 11, 0x7A2CA8);
    sys5(502, 348, 118, (long)" LinuxUser", 11, 0x28486C);

    // Botoes de envio rapido no rodape
    sys5(501, 10, 264, 140, 28, 0x2F74C4);
    sys5(502, 24, 271, (long)"Enviar Ola #yasmin", 11, 0xFFFFFF);

    sys5(501, 160, 264, 116, 28, 0x7E38B4);
    sys5(502, 182, 271, (long)"/ping Bot", 11, 0xFFFFFF);

    sys5(501, 286, 264, 156, 28, 0x2CA25C);
    sys5(502, 304, 271, (long)"Enviar Status v9.0", 11, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin IRC (#yasmin-os)", W, H);
    render();
    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty == 0) sys1(231, 0);
        if (ty == 1) {
            int my = (int)ev[2];
            if (my >= 264 && my <= 292) {
                if (extra_count < 3) extra_count++;
                else extra_count = 1;
                sys2(516, 880, 45);
                render();
            }
        }
    }
}

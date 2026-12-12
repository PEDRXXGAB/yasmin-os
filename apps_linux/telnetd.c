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

#define W 440
#define H 270

static int sessions = 0;
static char last_cmd[64] = "(aguardando conexao na porta 2323...)";

static int str_len(const char *s) {
    int n = 0;
    while (s[n]) n++;
    return n;
}

static void u32_str(uint32_t v, char *buf) {
    if (v == 0) { buf[0] = '0'; buf[1] = 0; return; }
    char t[12];
    int n = 0;
    while (v > 0 && n < 11) { t[n++] = (char)('0' + (v % 10)); v /= 10; }
    for (int i = 0; i < n; i++) buf[i] = t[n - 1 - i];
    buf[n] = 0;
}

static int starts_with(const char *s, const char *p) {
    int i = 0;
    while (p[i]) {
        char a = s[i];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (a != p[i]) return 0;
        i++;
    }
    return 1;
}

static void render(void) {
    sys5(501, 0, 0, W, H, 0x101A28);
    sys5(501, 0, 0, W, 42, 0x1E4674);
    sys5(502, 14, 12, (long)"Yasmin TelnetD v7.0  |  Shell Remoto TCP :2323", 13, 0xFFFFFF);

    sys5(501, 14, 54, W - 28, 52, 0x1A2E44);
    sys5(502, 24, 62, (long)"Status: ESCUTANDO TCP 0.0.0.0:2323 (hostfwd :2323)", 11, 0x56F298);
    sys5(502, 24, 82, (long)"Conecte do seu PC:  nc localhost 2323", 11, 0xB8DCFA);

    char sb[32];
    u32_str((uint32_t)sessions, sb);
    sys5(502, 16, 122, (long)"Sessoes remotas atendidas:", 12, 0x9AC4EC);
    sys5(502, 214, 122, (long)sb, 13, 0xFFFFFF);

    sys5(502, 16, 152, (long)"Ultimo comando remoto recebido:", 12, 0x9AC4EC);
    sys5(501, 14, 174, W - 28, 36, 0x0B121C);
    sys5(502, 24, 186, (long)last_cmd, 11, 0x62E6FF);

    sys5(502, 16, 226, (long)"Comandos remotos: help, ver, stats, clip, beep, quit", 11, 0x8CA8C4);
    sys3(503, 0, 0, 0);
}

static void send_str(long sid, const char *s) {
    sys3(512, sid, (long)s, str_len(s));
}

void _start(void) {
    sys3(500, (long)"Yasmin TelnetD :2323 (Ring 3)", W, H);
    render();

    uint32_t ev[3];
    char rx[256];
    char clip[256];

    for (;;) {
        if (sys1(507, (long)ev) < 0) {
            sys1(231, 0);
        }

        long sid = sys2(517, 2323, 180);
        if (sid >= 0) {
            sessions++;
            send_str(sid, "=== Yasmin OS v7.0 Remote Shell (TelnetD Ring 3) ===\r\nComandos: help | ver | stats | clip | beep | quit\r\nC:\\> ");
            long n = sys3(513, sid, (long)rx, 250);
            if (n > 0) {
                if (n > 60) n = 60;
                int k = 0;
                for (int i = 0; i < n; i++) {
                    if (rx[i] == '\r' || rx[i] == '\n') break;
                    last_cmd[k++] = rx[i];
                }
                last_cmd[k] = 0;

                if (starts_with(last_cmd, "ver")) {
                    send_str(sid, "Yasmin OS v7.0 AMD64 (Rust Hybrid Kernel + SMP + FAT32 + TLS 1.3)\r\n");
                } else if (starts_with(last_cmd, "stats")) {
                    uint32_t st[4] = {0, 0, 0, 0};
                    sys1(506, (long)st);
                    char b1[12], b2[12], b3[12];
                    u32_str(st[0], b1); u32_str(st[1], b2); u32_str(st[2], b3);
                    send_str(sid, "CPU="); send_str(sid, b1);
                    send_str(sid, "% | RAM="); send_str(sid, b2);
                    send_str(sid, " MB | Procs="); send_str(sid, b3);
                    send_str(sid, "\r\n");
                } else if (starts_with(last_cmd, "clip")) {
                    long cn = sys2(519, (long)clip, 250);
                    if (cn > 0) {
                        send_str(sid, "[Clipboard] ");
                        send_str(sid, clip);
                        send_str(sid, "\r\n");
                    } else {
                        send_str(sid, "[Clipboard] (vazio)\r\n");
                    }
                } else if (starts_with(last_cmd, "beep")) {
                    sys2(516, 880, 90);
                    send_str(sid, "[AC'97] Beep 880Hz reproduzido no Yasmin OS!\r\n");
                } else {
                    send_str(sid, "Yasmin OS v7.0 TelnetD OK! Comandos: ver, stats, clip, beep, quit\r\n");
                }
            }
            sys1(514, sid);
            render();
        }
        sys1(505, 40);
    }
}

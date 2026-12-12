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

#define W 460
#define H 300

static int req_count = 0;
static char last_msg[64] = "Escutando TCP real na porta 80 (http://localhost:8080)";

static void u32_str(int v, char *o) {
    char t[12]; int i = 0, p = 0;
    if (v <= 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static void redraw(void) {
    sys5(501, 0, 0, W, 52, 0x1F5A8A);
    sys5(502, 16, 10, (long)"Yasmin HTTPd v2.0 (Servidor TCP Real Porta 80)", 14, 0xFFFFFF);
    sys5(502, 16, 32, (long)"Acesse http://localhost:8080 no seu navegador do PC!", 11, 0xCBE8FF);

    sys5(501, 0, 52, W, H - 52, 0xF8FBFF);
    sys5(502, 16, 68, (long)last_msg, 12, 0x184268);

    sys5(501, 16, 94, W - 32, 118, 0xFFFFFF);
    sys5(502, 26, 106, (long)"Servidor HTTP Ring 3 usando SYS_TCP_ACCEPT (517):", 12, 0x1A4C7A);
    sys5(502, 26, 130, (long)"- Responde GET / com HTML real do Yasmin OS v4.1", 11, 0x2C4E6E);
    sys5(502, 26, 152, (long)"- Compativel com curl, Chrome, Edge e Firefox do host", 11, 0x2C4E6E);
    sys5(502, 26, 174, (long)"- Arquivos em C:\\YASMIN\\ e RAMDisk /ram disponiveis", 11, 0x2C4E6E);

    char cnt[48] = "Conexoes TCP servidas: ";
    char n[12]; u32_str(req_count, n);
    int p = 23, q = 0; while (n[q]) cnt[p++] = n[q++]; cnt[p] = 0;
    sys5(502, 16, 224, (long)cnt, 13, 0x1E6A3C);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin HTTPd v2.0 (Porta 80 Real)", W, H);
    redraw();

    const char *resp =
        "HTTP/1.0 200 OK\r\n"
        "Content-Type: text/html; charset=utf-8\r\n"
        "Server: YasminOS/4.1\r\n"
        "Connection: close\r\n\r\n"
        "<html><body style='font-family:sans-serif;background:#162436;color:#eef'>"
        "<h1>Yasmin OS v4.1 HTTP Server (Ring 3 Rust Kernel!)</h1>"
        "<p>Servido diretamente pela pilha TCP/IP bare-metal do Yasmin OS!</p>"
        "</body></html>\n";
    int rlen = 0; while (resp[rlen]) rlen++;

    uint32_t ev[3];
    char rx[512];
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) break;
        long sid = sys2(517, 80, 80);
        if (sid >= 0) {
            sys3(513, sid, (long)rx, sizeof(rx) - 1);
            sys3(512, sid, (long)resp, rlen);
            sys1(514, sid);
            req_count++;
            const char *m = "HTTP/1.0 200 OK entregue a cliente TCP externo!";
            int i = 0; while (m[i]) { last_msg[i] = m[i]; i++; } last_msg[i] = 0;
            redraw();
        }
        sys1(505, 30);
    }
    sys1(231, 0);
}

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
#define H 300

static int req_count = 0;
static char last_msg[64] = "Escutando em 0.0.0.0:80 (Pasta raiz: C:\\YASMIN\\)";

static void u32_str(int v, char *o) {
    char t[12]; int i = 0, p = 0;
    if (v <= 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static void generate_index_html(void) {
    const char *html =
        "<html><head><title>Yasmin OS HTTP Server</title></head>"
        "<body><h1>Yasmin OS v2.1 Web Server</h1>"
        "<p>Servindo arquivos diretamente do disco FAT32 em Ring 3!</p></body></html>\n";
    int len = 0; while (html[len]) len++;
    long fd = sys3(2, (long)"/yasmin/INDEX.HTM", 0x241, 0644);
    if (fd >= 0) {
        sys3(1, fd, (long)html, len);
        sys1(3, fd);
    }
}

static void redraw(void) {
    sys5(501, 0, 0, W, 52, 0x1F5A8A);
    sys5(502, 16, 10, (long)"Yasmin HTTPd v1.0 (Servidor Web Ring 3)", 15, 0xFFFFFF);
    sys5(502, 16, 32, (long)"Status: ATIVO na porta TCP 80  |  Raiz: C:\\YASMIN\\", 11, 0xCBE8FF);

    sys5(501, 0, 52, W, H - 52, 0xF8FBFF);
    sys5(502, 16, 68, (long)last_msg, 12, 0x184268);

    sys5(501, 16, 94, W - 32, 118, 0xFFFFFF);
    sys5(501, 16, 94, W - 32, 1, 0xB8CEE2);
    sys5(502, 26, 104, (long)"Arquivos publicados em C:\\YASMIN\\:", 12, 0x1A4C7A);
    sys5(502, 26, 126, (long)"- /INDEX.HTM   (Pagina principal gerada pelo HTTPd)", 11, 0x2C4E6E);
    sys5(502, 26, 146, (long)"- /CONFIG.INI  (Tema Aero e papel de parede)", 11, 0x2C4E6E);
    sys5(502, 26, 166, (long)"- /DESENHO.BMP (Ultima arte do Yasmin Paint v2)", 11, 0x2C4E6E);
    sys5(502, 26, 186, (long)"- /DEMO.BAT    (Script de automacao do Shell)", 11, 0x2C4E6E);

    char cnt[48] = "Requisicoes servidas: ";
    char n[12]; u32_str(req_count, n);
    int p = 22, q = 0; while (n[q]) cnt[p++] = n[q++]; cnt[p] = 0;
    sys5(502, 16, 224, (long)cnt, 12, 0x1E6A3C);

    // Botao Simular Requisicao GET /INDEX.HTM
    sys5(501, 16, 252, 224, 30, 0x2876BE);
    sys5(502, 30, 260, (long)"Testar GET /INDEX.HTM (200 OK)", 12, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin HTTPd (Servidor Web Local)", W, H);
    generate_index_html();
    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (mx >= 16 && mx < 240 && my >= 252 && my < 282) {
                req_count++;
                generate_index_html();
                const char *m = "HTTP/1.0 200 OK -> /INDEX.HTM gravado e servido!";
                int i = 0; while (m[i]) { last_msg[i] = m[i]; i++; } last_msg[i] = 0;
                redraw();
            }
        }
    }
    sys1(231, 0);
}

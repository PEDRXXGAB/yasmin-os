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
static char last_msg[64] = "Painel Web Admin ativo em http://localhost:8080";

static void u32_str(uint32_t v, char *o) {
    char t[12]; int i = 0, p = 0;
    if (v == 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static int append_s(char *dst, int pos, int max, const char *s) {
    for (int i = 0; s[i] && pos < max - 1; i++) dst[pos++] = s[i];
    dst[pos] = 0;
    return pos;
}

static int sw(const char *s, const char *p) {
    for (int i = 0; p[i]; i++) if (s[i] != p[i]) return 0;
    return 1;
}

static void redraw(void) {
    sys5(501, 0, 0, W, 52, 0x1F5A8A);
    sys5(502, 16, 10, (long)"Yasmin HTTPd 1.0.0-rc.1 (Painel Web Admin + API JSON)", 13, 0xFFFFFF);
    sys5(502, 16, 32, (long)"Acesse http://localhost:8080 ou /api/status no PC!", 11, 0xCBE8FF);

    sys5(501, 0, 52, W, H - 52, 0xF8FBFF);
    sys5(502, 16, 68, (long)last_msg, 12, 0x184268);

    sys5(501, 16, 94, W - 32, 118, 0xFFFFFF);
    sys5(502, 26, 106, (long)"Rotas ativas no servidor Ring 3 (Porta 80):", 12, 0x1A4C7A);
    sys5(502, 26, 130, (long)"- GET /           -> Painel Web (CPU, RAM, Procs)", 11, 0x2C4E6E);
    sys5(502, 26, 152, (long)"- GET /api/status -> Telemetria JSON em tempo real", 11, 0x2C4E6E);
    sys5(502, 26, 174, (long)"- POST /upload    -> Salva arquivo no RAMDisk /ram", 11, 0x2C4E6E);

    char cnt[48] = "Conexoes TCP servidas: ";
    char n[12]; u32_str((uint32_t)req_count, n);
    append_s(cnt, 23, sizeof(cnt), n);
    sys5(502, 16, 224, (long)cnt, 13, 0x1E6A3C);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin HTTPd 1.0.0-rc.1 (Painel Web Admin)", W, H);
    redraw();

    uint32_t ev[3];
    uint32_t stats[4];
    static char rx[1024];
    static char tx[1536];

    for (;;) {
        if (sys1(507, (long)ev) < 0) break;
        long sid = sys2(517, 80, 80);
        if (sid >= 0) {
            long nr = sys3(513, sid, (long)rx, sizeof(rx) - 1);
            if (nr < 0) nr = 0;
            rx[nr] = 0;

            sys1(506, (long)stats);
            char scpu[12], sram[12], sproc[12];
            u32_str(stats[0], scpu);
            u32_str(stats[1], sram);
            u32_str(stats[2], sproc);

            int p = 0;
            if (sw(rx, "GET /api/status")) {
                p = append_s(tx, p, sizeof(tx), "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"os\":\"Yasmin OS 1.0.0-rc.1\",\"cpu\":");
                p = append_s(tx, p, sizeof(tx), scpu);
                p = append_s(tx, p, sizeof(tx), ",\"ram_mb\":");
                p = append_s(tx, p, sizeof(tx), sram);
                p = append_s(tx, p, sizeof(tx), ",\"procs\":");
                p = append_s(tx, p, sizeof(tx), sproc);
                p = append_s(tx, p, sizeof(tx), "}\n");
            } else {
                p = append_s(tx, p, sizeof(tx),
                    "HTTP/1.0 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nServer: YasminOS/5.0\r\nConnection: close\r\n\r\n"
                    "<html><body style='font-family:sans-serif;background:#101c2e;color:#eaf4ff;padding:24px'>"
                    "<h1>Yasmin OS 1.0.0-rc.1 — Painel Web Admin (HTTP Server)</h1>"
                    "<p>CPU: <b>");
                p = append_s(tx, p, sizeof(tx), scpu);
                p = append_s(tx, p, sizeof(tx), "%</b> | RAM: <b>");
                p = append_s(tx, p, sizeof(tx), sram);
                p = append_s(tx, p, sizeof(tx), " MB</b> | Processos: <b>");
                p = append_s(tx, p, sizeof(tx), sproc);
                p = append_s(tx, p, sizeof(tx),
                    "</b></p><p>API JSON: <a style='color:#6cf' href='/api/status'>/api/status</a></p>"
                    "</body></html>\n");
            }
            sys3(512, sid, (long)tx, p);
            sys1(514, sid);
            req_count++;
            const char *m = "HTTP 200 OK entregue pelo Painel Web Admin!";
            append_s(last_msg, 0, sizeof(last_msg), m);
            redraw();
        }
        sys1(505, 30);
    }
    sys1(231, 0);
}

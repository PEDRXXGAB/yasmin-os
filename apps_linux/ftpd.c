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

#define W 450
#define H 270

static int sessions = 0;
static char status_msg[64] = "Escutando FTP na porta 21 (host: localhost:2121)";

static int slen(const char *s) { int n = 0; while (s[n]) n++; return n; }
static int sw(const char *s, const char *p) {
    for (int i = 0; p[i]; i++) if (s[i] != p[i]) return 0;
    return 1;
}

static void redraw(void) {
    sys5(501, 0, 0, W, 48, 0x264A78);
    sys5(502, 14, 12, (long)"Yasmin FTPd v4.1 (Servidor FTP Ring 3 - Porta 21)", 14, 0xFFFFFF);
    sys5(501, 0, 48, W, H - 48, 0xF8FBFF);
    sys5(502, 14, 64, (long)status_msg, 12, 0x1A4870);
    sys5(502, 14, 96, (long)"Comandos FTP suportados: USER, PASS, SYST, PWD, NOOP, QUIT", 11, 0x2E5070);
    sys5(502, 14, 122, (long)"Conecte do host com: ftp localhost 2121 (ou nc localhost 2121)", 11, 0x2E5070);
    sys3(503, 0, 0, 0);
}

static void send_str(long sid, const char *s) {
    sys3(512, sid, (long)s, slen(s));
}

void _start(void) {
    sys3(500, (long)"Yasmin FTPd (Servidor FTP Porta 21)", W, H);
    redraw();

    uint32_t ev[3];
    char rx[256];
    for (;;) {
        if (sys1(507, (long)ev) < 0) break;
        long sid = sys2(517, 21, 80);
        if (sid >= 0) {
            sessions++;
            send_str(sid, "220 Yasmin OS v4.1 FTPd pronto!\r\n");
            for (int step = 0; step < 12; step++) {
                long n = sys3(513, sid, (long)rx, sizeof(rx) - 1);
                if (n <= 0) break;
                rx[n] = 0;
                if (sw(rx, "USER")) send_str(sid, "331 Usuario OK, digite PASS\r\n");
                else if (sw(rx, "PASS")) send_str(sid, "230 Login aceito no Yasmin OS v5.0!\r\n");
                else if (sw(rx, "SYST")) send_str(sid, "215 UNIX Type: L8 YasminOS\r\n");
                else if (sw(rx, "PWD"))  send_str(sid, "257 \"/ram\" e o diretorio atual\r\n");
                else if (sw(rx, "PASV")) send_str(sid, "227 Entering Passive Mode (10,0,2,15,8,52).\r\n");
                else if (sw(rx, "LIST")) {
                    send_str(sid, "150 Abrindo lista de arquivos...\r\n");
                    long dsid = sys2(517, 2100, 1000);
                    if (dsid >= 0) {
                        send_str(dsid, "-rw-r--r-- 1 root root 128 Jan 01 LEIAME.TXT\r\n-rw-r--r-- 1 root root 256 Jan 01 PLANILHA.CSV\r\n");
                        sys1(514, dsid);
                    }
                    send_str(sid, "226 Lista enviada com sucesso.\r\n");
                }
                else if (sw(rx, "STOR ")) {
                    send_str(sid, "150 Pronto para receber arquivo em /ram...\r\n");
                    long dsid = sys2(517, 2100, 1000);
                    if (dsid >= 0) {
                        static char fbuf[2048];
                        long fn = sys3(513, dsid, (long)fbuf, sizeof(fbuf));
                        if (fn > 0) {
                            long fd = sys3(2, (long)"/ram/UPLOAD.TXT", 0x241, 0644);
                            if (fd >= 0) { sys3(1, fd, (long)fbuf, fn); sys1(3, fd); }
                        }
                        sys1(514, dsid);
                    }
                    send_str(sid, "226 Arquivo salvo em /ram/UPLOAD.TXT!\r\n");
                }
                else if (sw(rx, "QUIT")) { send_str(sid, "221 Ate logo!\r\n"); break; }
                else send_str(sid, "200 Comando OK\r\n");
            }
            sys1(514, sid);
            const char *m = "Sessao FTP concluida com cliente externo!";
            int i = 0; while (m[i]) { status_msg[i] = m[i]; i++; } status_msg[i] = 0;
            redraw();
        }
        sys1(505, 30);
    }
    sys1(231, 0);
}

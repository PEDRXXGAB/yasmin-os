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
#define H 340

static char msgs[8][64] = {
    "YasminBot: Bem-vindo ao Yasmin Live Messenger!",
    "YasminBot: Digite abaixo ou conecte via TCP :9000",
    "", "", "", "", "", ""
};
static int msg_cnt = 2;
static char input_buf[52] = "";
static int inp_len = 0;
static int nudge_flash = 0;

static void push_msg(const char *prefix, const char *text) {
    if (msg_cnt >= 8) {
        for (int i = 0; i < 7; i++) {
            for (int k = 0; k < 64; k++) msgs[i][k] = msgs[i + 1][k];
        }
        msg_cnt = 7;
    }
    int p = 0;
    for (int i = 0; prefix[i] && p < 62; i++) msgs[msg_cnt][p++] = prefix[i];
    for (int i = 0; text[i] && p < 62; i++) msgs[msg_cnt][p++] = text[i];
    msgs[msg_cnt][p] = 0;
    msg_cnt++;
}

static void redraw(void) {
    // Cabecalho classico verde-agua Windows Live Messenger (Vista!)
    uint32_t hdr = nudge_flash ? 0xE67E22 : 0x22866C;
    sys5(501, 0, 0, W, 52, hdr);
    sys5(502, 14, 10, (long)"Yasmin Live Messenger (Online)", 15, 0xFFFFFF);
    sys5(502, 14, 32, (long)"Porta TCP 9000 ativa (host: nc localhost 9000)", 11, 0xD4F8EC);

    // Botao Chamar Atencao (Nudge!)
    sys5(501, 314, 12, 114, 28, 0x165E4C);
    sys5(502, 322, 19, (long)"Chamar Atencao", 11, 0xFFFFFF);

    // Historico de chat
    sys5(501, 0, 52, W, 224, 0xF5FAFF);
    sys5(501, 10, 60, W - 20, 208, 0xFFFFFF);
    for (int i = 0; i < msg_cnt; i++) {
        uint32_t col = (msgs[i][0] == 'V') ? 0x104E8B : 0x1A6B4A;
        sys5(502, 18, 68 + i * 24, (long)msgs[i], 12, col);
    }

    // Caixa de digitacao + Botao Enviar
    sys5(501, 0, 276, W, 64, 0xDDEBF7);
    sys5(501, 10, 288, 332, 34, 0xFFFFFF);
    char disp[56];
    int i = 0; while (input_buf[i]) { disp[i] = input_buf[i]; i++; }
    disp[i] = '|'; disp[i + 1] = 0;
    sys5(502, 18, 298, (long)disp, 12, 0x18324E);

    sys5(501, 350, 288, 80, 34, 0x2478C4);
    sys5(502, 368, 298, (long)"Enviar", 12, 0xFFFFFF);

    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"Yasmin Live Messenger (MSN Vista)", W, H);
    redraw();

    uint32_t ev[3];
    char rx[128];
    for (;;) {
        long r = sys1(507, (long)ev);
        if (r < 0) break;
        if (r == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 52 && mx >= 314) {
                nudge_flash = 1;
                push_msg("* ", "Voce chamou a atencao! (Nudge AC'97)");
                redraw();
                sys2(516, 880, 90);
                sys2(516, 660, 90);
                nudge_flash = 0;
                redraw();
            } else if (my >= 284 && mx >= 350 && inp_len > 0) {
                push_msg("Voce: ", input_buf);
                inp_len = 0; input_buf[0] = 0;
                redraw();
            }
        } else if (r == 3) {
            char c = (char)ev[1];
            if (c == 8 && inp_len > 0) { input_buf[--inp_len] = 0; redraw(); }
            else if (c == '\r' && inp_len > 0) {
                push_msg("Voce: ", input_buf);
                inp_len = 0; input_buf[0] = 0;
                redraw();
            } else if (c >= 32 && c < 127 && inp_len < 48) {
                input_buf[inp_len++] = c; input_buf[inp_len] = 0;
                redraw();
            }
        }
        // Checa mensagens TCP chegando na porta 9000!
        long sid = sys2(517, 9000, 30);
        if (sid >= 0) {
            long n = sys3(513, sid, (long)rx, sizeof(rx) - 1);
            if (n > 0) {
                rx[n] = 0;
                for (int k = 0; k < n; k++) if (rx[k] == '\r' || rx[k] == '\n') rx[k] = 0;
                push_msg("TCP: ", rx);
                const char *ack = "Yasmin MSN recebeu sua mensagem!\r\n";
                int al = 0; while (ack[al]) al++;
                sys3(512, sid, (long)ack, al);
                redraw();
            }
            sys1(514, sid);
        }
        sys1(505, 25);
    }
    sys1(231, 0);
}

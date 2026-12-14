#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    mov (%rsp), %rdi\n"
    "    lea 8(%rsp), %rsi\n"
    "    andq $-16, %rsp\n"
    "    call notepad_main\n"
    "    mov %rax, %rdi\n"
    "    mov $231, %rax\n"
    "    syscall\n"
);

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

#define W 480
#define H 330
#define MAX_TEXT 2048

static char text_buf[MAX_TEXT];
static int text_len = 0;
static char current_file[64] = "C:\\NOTA.TXT";
static char status_msg[64] = "Pronto (Ring 3 VFS)";

static void str_copy(char *dst, const char *src, int max) {
    int i = 0;
    while (src[i] && i < max - 1) { dst[i] = src[i]; i++; }
    dst[i] = 0;
}

static void load_file(const char *path) {
    str_copy(current_file, path, sizeof(current_file));
    long fd = sys3(2, (long)path, 0, 0); // O_RDONLY
    if (fd < 0) {
        text_len = 0;
        text_buf[0] = 0;
        str_copy(status_msg, "Novo arquivo em branco", sizeof(status_msg));
        return;
    }
    long n = sys3(0, fd, (long)text_buf, MAX_TEXT - 1);
    sys1(3, fd);
    text_len = (n > 0) ? (int)n : 0;
    text_buf[text_len] = 0;
    str_copy(status_msg, "Arquivo carregado via VFS", sizeof(status_msg));
}

static void save_file(void) {
    // O_WRONLY | O_CREAT | O_TRUNC = 01101 octal = 577
    char path[sizeof(current_file)];
    if (sys3(531, 1, (long)path, sizeof(path)) < 0) return;
    str_copy(current_file, path, sizeof(current_file));
    long fd = sys3(2, (long)current_file, 01101, 0644);
    if (fd < 0) {
        str_copy(status_msg, "Erro ao abrir para gravar!", sizeof(status_msg));
        return;
    }
    if (text_len > 0) {
        sys3(1, fd, (long)text_buf, text_len);
    }
    sys1(3, fd);
    str_copy(status_msg, "Salvo no disco SATA FAT32!", sizeof(status_msg));
}

static void redraw(void) {
    // Barra de ferramentas superior estilo Windows Vista
    sys5(501, 0, 0, W, 34, 0xE6F0FA);
    sys5(501, 0, 34, W, 1, 0xA8C2DA);

    // Botoes: [ Salvar ] [ Abrir Leiame ] [ Limpar ]
    const char *labels[3] = { "Salvar", "Abrir", "Limpar" };
    int bx[3] = { 10, 88, 186 };
    int bw[3] = { 70, 90, 70 };
    for (int i = 0; i < 3; i++) {
        sys5(501, bx[i], 5, bw[i], 24, 0x7CA2C6);
        sys5(501, bx[i] + 1, 6, bw[i] - 2, 22, 0xF7FBFF);
        sys5(502, bx[i] + 10, 10, (long)labels[i], 13, 0x163858);
    }
    sys5(502, 270, 10, (long)current_file, 12, 0x466A8C);

    // Area branca de edicao
    sys5(501, 0, 35, W, H - 59, 0xFFFFFF);

    // Renderiza linhas com cursor '|'
    int y = 44;
    int line_start = 0;
    char line[80];
    for (int i = 0; i <= text_len; i++) {
        if (i == text_len || text_buf[i] == '\n' || (i - line_start) >= 58) {
            int len = i - line_start;
            for (int k = 0; k < len && k < 76; k++) {
                char c = text_buf[line_start + k];
                line[k] = (c == '\r') ? ' ' : c;
            }
            if (i == text_len && len < 76) {
                line[len++] = '|';
            }
            line[len] = 0;
            if (len > 0 && y < H - 38) {
                sys5(502, 12, y, (long)line, 14, 0x142230);
            }
            y += 20;
            line_start = (i < text_len && text_buf[i] == '\n') ? (i + 1) : i;
            if (y >= H - 36) break;
        }
    }

    // Barra de status inferior
    sys5(501, 0, H - 24, W, 1, 0xB8CEE2);
    sys5(501, 0, H - 23, W, 23, 0xEAF2FA);
    sys5(502, 10, H - 18, (long)status_msg, 12, 0x2E5072);
    sys5(502, W - 115, H - 18, (long)"Ring 3 ELF64", 12, 0x6A1B9A);

    sys3(503, 0, 0, 0);
}

int notepad_main(int argc, char **argv) {
    sys3(500, (long)"Bloco de Notas (Ring 3 VFS)", W, H);
    if (argc > 1 && argv[1] && argv[1][0]) {
        load_file(argv[1]);
    } else {
        load_file("C:\\NOTA.TXT");
        if (text_len == 0) {
            const char *welcome = "Escreva aqui e clique em Salvar!\nGravacao direta em FAT32 via VFS.";
            str_copy(text_buf, welcome, MAX_TEXT);
            text_len = 0;
            while (text_buf[text_len]) text_len++;
        }
    }

    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        uint32_t ty = ev[0];
        if (ty == 1) {
            int mx = (int)ev[1];
            int my = (int)ev[2];
            if (my >= 5 && my <= 29) {
                if (mx >= 10 && mx <= 80) {
                    save_file();
                } else if (mx >= 88 && mx <= 178) {
                    char path[sizeof(current_file)];
                    if (sys3(531, 0, (long)path, sizeof(path)) >= 0) load_file(path);
                } else if (mx >= 186 && mx <= 256) {
                    text_len = 0;
                    text_buf[0] = 0;
                    str_copy(status_msg, "Texto limpo", sizeof(status_msg));
                }
                redraw();
            }
        } else if (ty == 3) {
            uint8_t ch = (uint8_t)ev[1];
            if (ch == 3) {
                sys3(518, (long)text_buf, text_len, 0);
            } else if (ch == 22) {
                long n = sys3(519, (long)(text_buf + text_len), MAX_TEXT - text_len, 0);
                if (n > 0) { text_len += (int)n; redraw(); }
            } else if (ch == 8) {
                if (text_len > 0) {
                    text_len--;
                    text_buf[text_len] = 0;
                    str_copy(status_msg, "Modificado (clique Salvar)", sizeof(status_msg));
                    redraw();
                }
            } else if (ch == '\r') {
                if (text_len < MAX_TEXT - 2) {
                    text_buf[text_len++] = '\n';
                    text_buf[text_len] = 0;
                    str_copy(status_msg, "Modificado (clique Salvar)", sizeof(status_msg));
                    redraw();
                }
            } else if (ch >= 32 && ch < 127) {
                if (text_len < MAX_TEXT - 2) {
                    text_buf[text_len++] = (char)ch;
                    text_buf[text_len] = 0;
                    str_copy(status_msg, "Modificado (clique Salvar)", sizeof(status_msg));
                    redraw();
                }
            }
        }
    }

    sys1(231, 0);
    return 0;
}

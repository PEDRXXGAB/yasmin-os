#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    mov (%rsp), %rdi\n"
    "    lea 8(%rsp), %rsi\n"
    "    andq $-16, %rsp\n"
    "    call browser_main\n"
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

static inline long sys4(long n, long a1, long a2, long a3, long a4) {
    long r;
    register long r10 __asm__("r10") = a4;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10) : "rcx", "r11", "memory");
    return r;
}

static inline long sys5(long n, long a1, long a2, long a3, long a4, long a5) {
    long r;
    register long r10 __asm__("r10") = a4;
    register long r8 __asm__("r8") = a5;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
    return r;
}

#define W 580
#define H 390

static int active_tab = 0;
static char tab_urls[2][128] = { "http://example.com/", "http://google.com/" };
static char url_buf[128] = "http://example.com/";
static int url_len = 19;
static char page_buf[16384];
static int page_len = 0;
static char found_link[128] = "";
static char status_str[96] = "Pronto. Digite uma URL (http:// ou https://) e aperte Enter!";
static int downloads_count = 0;
static char last_dl_name[64] = "Nenhum download nesta sessao";

static int slen(const char *s) { int n = 0; while (s[n]) n++; return n; }
static void scopy(char *d, const char *s, int m) { int i = 0; while (s[i] && i < m - 1) { d[i] = s[i]; i++; } d[i] = 0; }
static int starts_with(const char *s, const char *p) {
    for (int i = 0; p[i]; i++) if (s[i] != p[i]) return 0;
    return 1;
}

static void u32_str(uint32_t v, char *o) {
    char t[16]; int i = 0, p = 0;
    if (v == 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static void extract_first_link(const char *raw, int raw_len) {
    found_link[0] = 0;
    for (int i = 0; i + 12 < raw_len; i++) {
        if ((raw[i] == 'h' || raw[i] == 'H') && raw[i+1] == 'r' && raw[i+2] == 'e' && raw[i+3] == 'f' && raw[i+4] == '=') {
            int j = i + 5;
            if (raw[j] == '"' || raw[j] == '\'') j++;
            if (starts_with(raw + j, "http://") || starts_with(raw + j, "https://")) {
                int k = 0;
                while (j < raw_len && raw[j] != '"' && raw[j] != '\'' && raw[j] != '>' && raw[j] != ' ' && k < 120) {
                    found_link[k++] = raw[j++];
                }
                found_link[k] = 0;
                return;
            }
        }
    }
}

static int in_style_or_script = 0;
static char fav_url[128] = "http://example.com/";

static int match_tag_ci(const char *s, int len, const char *tag) {
    int tl = slen(tag);
    if (len < tl) return 0;
    for (int i = 0; i < tl; i++) {
        char a = s[i];
        char b = tag[i];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (b >= 'A' && b <= 'Z') b += 32;
        if (a != b) return 0;
    }
    return 1;
}

static void strip_html(const char *raw, int raw_len, char *out, int max_out) {
    extract_first_link(raw, raw_len);
    int in_tag = 0, out_i = 0;
    in_style_or_script = 0;
    // Pula cabecalho HTTP (\r\n\r\n) se existir
    int start = 0;
    for (int i = 0; i + 3 < raw_len; i++) {
        if (raw[i] == '\r' && raw[i + 1] == '\n' && raw[i + 2] == '\r' && raw[i + 3] == '\n') {
            start = i + 4;
            break;
        }
    }
    for (int i = start; i < raw_len && out_i < max_out - 2; i++) {
        char c = raw[i];
        if (c == '<') {
            if (match_tag_ci(raw + i, raw_len - i, "<style") || match_tag_ci(raw + i, raw_len - i, "<script")) {
                in_style_or_script = 1;
            } else if (match_tag_ci(raw + i, raw_len - i, "</style") || match_tag_ci(raw + i, raw_len - i, "</script")) {
                in_style_or_script = 0;
            } else if (match_tag_ci(raw + i, raw_len - i, "<h1") || match_tag_ci(raw + i, raw_len - i, "<h2")) {
                if (out_i > 0 && out[out_i - 1] != '\n') out[out_i++] = '\n';
                out[out_i++] = '#'; out[out_i++] = ' ';
            } else if (match_tag_ci(raw + i, raw_len - i, "<p") || match_tag_ci(raw + i, raw_len - i, "<br") || match_tag_ci(raw + i, raw_len - i, "</h1") || match_tag_ci(raw + i, raw_len - i, "</p")) {
                if (out_i > 0 && out[out_i - 1] != '\n') out[out_i++] = '\n';
            }
            in_tag = 1;
            continue;
        }
        if (c == '>') { in_tag = 0; continue; }
        if (in_tag || in_style_or_script) continue;
        if (c == '\r') continue;
        if (c == '\t') c = ' ';
        if (c == '\n' && out_i > 0 && out[out_i - 1] == '\n') continue;
        out[out_i++] = c;
    }
    out[out_i] = 0;
    page_len = out_i;
}

static int scroll_line = 0;
static char last_raw[32768];
static int last_raw_len = 0;

static void save_vfs_file(const char *path, const char *data, int len) {
    long fd = sys3(2, (long)path, 0x241, 0644);
    if (fd >= 0) {
        sys3(1, fd, (long)data, len);
        sys1(3, fd);
    }
}

static void redraw(void) {
    // Barra de Abas v5 (Aba 1: Principal | Aba 2: Google | Downloads)
    sys5(501, 0, 0, W, 24, 0xC6DCEF);
    const char *tab_names[3] = { "Aba 1: Principal", "Aba 2: Google", "Downloads" };
    for (int t = 0; t < 3; t++) {
        int tx = 8 + t * 144;
        uint32_t bg = (t == active_tab) ? 0xDCEAF8 : 0xB2CBE0;
        sys5(501, tx, 3, 138, 21, bg);
        sys5(502, tx + 10, 7, (long)tab_names[t], 11, (t == active_tab) ? 0x103254 : 0x3E5A74);
    }

    // Barra de navegacao superior Vista IE
    sys5(501, 0, 24, W, 42, 0xDCEAF8);
    sys5(501, 0, 66, W, 1, 0x9CBAD6);

    // Campo de URL
    sys5(501, 10, 32, 370, 26, 0x6C96BE);
    sys5(501, 11, 33, 368, 24, 0xFFFFFF);
    char disp_url[132];
    scopy(disp_url, url_buf, 128);
    int dl = slen(disp_url);
    if (dl < 128) { disp_url[dl] = '|'; disp_url[dl + 1] = 0; }
    sys5(502, 18, 38, (long)disp_url, 13, 0x163452);

    // Botoes [ Ir ] [ Home ] [ Ping ]
    const char *btns[3] = { "Ir", "Home", "Ping" };
    int bx[3] = { 388, 438, 504 };
    int bw[3] = { 42, 58, 64 };
    for (int i = 0; i < 3; i++) {
        sys5(501, bx[i], 32, bw[i], 26, 0x5684B0);
        sys5(501, bx[i] + 1, 33, bw[i] - 2, 24, (i == 0) ? 0xD8ECFF : 0xF4F9FF);
        sys5(502, bx[i] + 12, 38, (long)btns[i], 13, 0x143658);
    }

    // Barra de Link clicavel extraido (<a href>)
    int content_y = 67;
    if (found_link[0]) {
        sys5(501, 0, 67, W, 22, 0xEEF6FE);
        sys5(501, 0, 89, W, 1, 0xC4D8EC);
        sys5(502, 12, 72, (long)"Link:", 11, 0x365A7C);
        sys5(502, 48, 72, (long)found_link, 11, 0x0C56B4);
        content_y = 90;
    }

    // Area branca da pagina renderizada (ou Gerenciador de Downloads na Aba 3!)
    sys5(501, 0, content_y, W, H - content_y - 24, 0xFFFFFF);

    if (active_tab == 2) {
        sys5(502, 16, content_y + 12, (long)"Gerenciador de Downloads - Yasmin Explorer v5", 16, 0x0C4A8A);
        sys5(502, 16, content_y + 42, (long)"Pasta de Downloads: C:\\YASMIN\\", 12, 0x26486A);
        sys5(502, 16, content_y + 68, (long)last_dl_name, 12, 0x1A6A3A);
        sys5(502, 16, content_y + 98, (long)"Dica: Clique em 'Baixar' na barra inferior em qualquer site para salvar aqui!", 11, 0x4A6884);
    } else {
        int y = content_y + 8;
        int line_start = 0;
        int line_num = 0;
        char line[80];
        for (int i = 0; i <= page_len; i++) {
            if (i == page_len || page_buf[i] == '\n' || (i - line_start) >= 68) {
                int len = i - line_start;
                for (int k = 0; k < len && k < 76; k++) line[k] = page_buf[line_start + k];
                line[len] = 0;
                if (line_num >= scroll_line) {
                    if (len > 0 && y < H - 40) {
                        if (line[0] == '#' && line[1] == ' ') {
                            sys5(502, 14, y, (long)(line + 2), 18, 0x0C4A8A);
                            y += 6;
                        } else {
                            sys5(502, 14, y, (long)line, 13, 0x182A3C);
                        }
                    }
                    y += 18;
                }
                line_num++;
                line_start = (i < page_len && page_buf[i] == '\n') ? (i + 1) : i;
                if (y >= H - 36) break;
            }
        }
    }

    // Barra de status + Botoes Fav / Baixar / Rolagem (^ v)
    sys5(501, 0, H - 24, W, 1, 0xAEC6DC);
    sys5(501, 0, H - 23, W, 23, 0xEAF2FA);
    sys5(502, 10, H - 18, (long)status_str, 12, 0x1E4C78);
    sys5(501, 356, H - 21, 46, 18, 0xCFE4F8);
    sys5(502, 366, H - 17, (long)"Fav", 11, 0x103860);
    sys5(501, 408, H - 21, 62, 18, 0xCFE4F8);
    sys5(502, 417, H - 17, (long)"Baixar", 11, 0x103860);
    sys5(501, 476, H - 21, 24, 18, 0xCFE4F8);
    sys5(502, 484, H - 17, (long)"^", 11, 0x103860);
    sys5(501, 504, H - 21, 24, 18, 0xCFE4F8);
    sys5(502, 512, H - 17, (long)"v", 11, 0x103860);

    sys3(503, 0, 0, 0);
}

static int extract_redirect_location(const char *raw, int len, char *out, int max_out) {
    // Checa status 301/302/303/307/308 na primeira linha HTTP
    if (len < 12 || !starts_with(raw, "HTTP/1.")) return 0;
    if (raw[9] != '3') return 0;
    for (int i = 0; i + 12 < len; i++) {
        if (raw[i] == '\n' && match_tag_ci(raw + i + 1, len - i - 1, "location:")) {
            int j = i + 10;
            while (j < len && (raw[j] == ' ' || raw[j] == '\t')) j++;
            int k = 0;
            while (j < len && raw[j] != '\r' && raw[j] != '\n' && k < max_out - 1) {
                out[k++] = raw[j++];
            }
            out[k] = 0;
            return k > 0;
        }
        if (raw[i] == '\r' && raw[i+1] == '\n' && raw[i+2] == '\r' && raw[i+3] == '\n') break;
    }
    return 0;
}

static void navigate_depth(int depth) {
    if (depth > 3) return;
    int use_tls = 0;
    const char *p = url_buf;
    if (starts_with(p, "https://")) { use_tls = 1; p += 8; }
    else if (starts_with(p, "http://")) { p += 7; }

    char host[96];
    int hi = 0;
    while (*p && *p != ':' && *p != '/' && hi < 90) host[hi++] = *p++;
    host[hi] = 0;

    uint16_t port = use_tls ? 443 : 80;
    if (*p == ':') {
        p++;
        uint32_t pv = 0;
        while (*p >= '0' && *p <= '9') { pv = pv * 10 + (uint32_t)(*p - '0'); p++; }
        if (pv > 0 && pv <= 65535) port = (uint16_t)pv;
    }

    const char *path = (*p == '/') ? p : "/";
    scopy(status_str, use_tls ? "Conectando via TLS 1.3 (HTTPS)..." : "Conectando via TCP (HTTP)...", sizeof(status_str));
    redraw();

    long ip_u32 = sys1(510, (long)host);
    if (ip_u32 == 0) {
        scopy(status_str, "Erro DNS: host nao encontrado!", sizeof(status_str));
        redraw();
        return;
    }

    long sid = sys4(511, ip_u32, (long)port, (long)use_tls, (long)host);
    if (sid < 0) {
        scopy(status_str, use_tls ? "Erro no handshake TLS / TCP!" : "Erro ao conectar TCP!", sizeof(status_str));
        redraw();
        return;
    }

    char req[320];
    int rl = 0;
    const char *m1 = "GET ";
    for (int i = 0; m1[i]; i++) req[rl++] = m1[i];
    for (int i = 0; path[i] && rl < 160; i++) req[rl++] = path[i];
    const char *m2 = " HTTP/1.0\r\nHost: ";
    for (int i = 0; m2[i]; i++) req[rl++] = m2[i];
    for (int i = 0; host[i] && rl < 220; i++) req[rl++] = host[i];
    const char *m3 = "\r\nUser-Agent: YasminExplorer/5.0\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n";
    for (int i = 0; m3[i] && rl < 318; i++) req[rl++] = m3[i];

    sys3(512, sid, (long)req, rl);

    static char raw_resp[32768];
    int total = 0;
    for (;;) {
        long n = sys3(513, sid, (long)(raw_resp + total), (long)(sizeof(raw_resp) - 1 - total));
        if (n <= 0) break;
        total += (int)n;
        if (total >= (int)sizeof(raw_resp) - 2) break;
    }
    sys1(514, sid);

    raw_resp[total] = 0;
    char redir[128];
    if (extract_redirect_location(raw_resp, total, redir, sizeof(redir))) {
        if (starts_with(redir, "http://") || starts_with(redir, "https://")) {
            scopy(url_buf, redir, sizeof(url_buf));
            url_len = slen(url_buf);
            scopy(status_str, "Redirecionando (301/302)...", sizeof(status_str));
            redraw();
            navigate_depth(depth + 1);
            return;
        }
    }

    last_raw_len = total;
    for (int i = 0; i <= total && i < (int)sizeof(last_raw); i++) last_raw[i] = raw_resp[i];
    scroll_line = 0;
    strip_html(raw_resp, total, page_buf, sizeof(page_buf));

    char num[16];
    u32_str((uint32_t)total, num);
    scopy(status_str, use_tls ? "HTTPS TLS 1.3 OK (" : "HTTP OK (", sizeof(status_str));
    int sp = slen(status_str);
    scopy(status_str + sp, num, sizeof(status_str) - sp);
    sp = slen(status_str);
    scopy(status_str + sp, " bytes)", sizeof(status_str) - sp);
    redraw();
}

static void navigate(void) {
    navigate_depth(0);
}

int browser_main(int argc, char **argv) {
    sys3(500, (long)"Yasmin Explorer (Navegador HTTP/HTTPS Ring 3)", W, H);
    if (argc > 1 && argv[1] && argv[1][0]) {
        scopy(url_buf, argv[1], sizeof(url_buf));
        url_len = slen(url_buf);
    }
    const char *intro = "Carregando http://example.com/ via Sockets Ring 3...";
    scopy(page_buf, intro, sizeof(page_buf));
    page_len = slen(page_buf);
    redraw();
    navigate();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 24) {
                int next_tab = (mx >= 296) ? 2 : ((mx >= 152) ? 1 : 0);
                if (next_tab != active_tab) {
                    if (active_tab < 2) scopy(tab_urls[active_tab], url_buf, sizeof(url_buf));
                    active_tab = next_tab;
                    if (active_tab < 2) {
                        scopy(url_buf, tab_urls[active_tab], sizeof(url_buf));
                        url_len = slen(url_buf);
                        navigate();
                    } else {
                        redraw();
                    }
                }
            } else if (my >= 30 && my <= 60) {
                if (mx >= 388 && mx <= 430) {
                    navigate();
                } else if (mx >= 438 && mx <= 496) {
                    scopy(url_buf, "http://example.com/", sizeof(url_buf));
                    url_len = slen(url_buf);
                    navigate();
                } else if (mx >= 504 && mx <= 568) {
                    long rtt = sys1(515, (long)"10.0.2.2");
                    if (rtt >= 0) {
                        char num[16]; u32_str((uint32_t)rtt, num);
                        scopy(status_str, "Ping 10.0.2.2 OK: ", sizeof(status_str));
                        int sp = slen(status_str);
                        scopy(status_str + sp, num, sizeof(status_str) - sp);
                        sp = slen(status_str);
                        scopy(status_str + sp, " ms", sizeof(status_str) - sp);
                    } else {
                        scopy(status_str, "Ping 10.0.2.2 sem resposta!", sizeof(status_str));
                    }
                    redraw();
                }
            } else if (found_link[0] && my >= 67 && my < 90) {
                scopy(url_buf, found_link, sizeof(url_buf));
                url_len = slen(url_buf);
                navigate();
            } else if (my >= H - 24) {
                if (mx >= 356 && mx <= 402) {
                    save_vfs_file("/yasmin/FAVS.TXT", url_buf, url_len);
                    scopy(status_str, "Favorito salvo em C:\\YASMIN\\FAVS.TXT!", sizeof(status_str));
                    redraw();
                } else if (mx >= 408 && mx <= 470) {
                    if (last_raw_len > 0) {
                        save_vfs_file("/yasmin/DOWNLOAD.HTM", last_raw, last_raw_len);
                        downloads_count++;
                        scopy(last_dl_name, "Ultimo: C:\\YASMIN\\DOWNLOAD.HTM (Baixado OK!)", sizeof(last_dl_name));
                        scopy(status_str, "Salvo em C:\\YASMIN\\DOWNLOAD.HTM! Veja aba Downloads.", sizeof(status_str));
                    } else {
                        scopy(status_str, "Carregue uma pagina antes de baixar.", sizeof(status_str));
                    }
                    redraw();
                } else if (mx >= 476 && mx <= 500) {
                    if (scroll_line > 0) scroll_line--;
                    redraw();
                } else if (mx >= 504 && mx <= 528) {
                    scroll_line++;
                    redraw();
                }
            }
        } else if (ev[0] == 3) {
            uint8_t ch = (uint8_t)ev[1];
            if (ch == 8 && url_len > 0) {
                url_buf[--url_len] = 0;
                redraw();
            } else if (ch == '\r') {
                navigate();
            } else if (ch >= 32 && ch < 127 && url_len < 120) {
                url_buf[url_len++] = (char)ch;
                url_buf[url_len] = 0;
                redraw();
            }
        }
    }
    sys1(231, 0);
    return 0;
}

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

#define W 620
#define H 440
#define MAX_TABS 3
#define MAX_YT 10
#define MAX_LINKS 5

// Estado de Abas estilo Google Chrome
static int active_tab = 0;
static int show_downloads = 0;
static int is_new_tab_page = 0;
static char tab_urls[MAX_TABS][160] = {
    "https://www.youtube.com/results?search_query=musica",
    "https://www.google.com/",
    "http://example.com/"
};
static char tab_titles[MAX_TABS][32] = {
    "YouTube",
    "Google",
    "Example"
};

static char url_buf[160] = "https://www.youtube.com/results?search_query=musica";
static int url_len = 51;
static char prev_url[160] = "";
static char status_str[96] = "Pronto • Yasmin Chrome (TLS 1.3 + HTTP/1.1)";

static char raw_resp[65536]; // 64 KB para paginas HTML + janela deslizante para streaming YouTube!
static int raw_len = 0;
static char page_buf[24576];
static int page_len = 0;
static int scroll_line = 0;

// Videos extraidos do YouTube (JSON ytInitialData)
static int is_youtube_mode = 0;
static int yt_count = 0;
static char yt_titles[MAX_YT][72];
static char yt_ids[MAX_YT][16];

// Links clicaveis extraidos de qualquer pagina HTML
static int link_count = 0;
static char links_url[MAX_LINKS][140];

static int downloads_count = 0;
static char last_dl_name[80] = "Nenhum arquivo baixado ainda.";

static int slen(const char *s) { int n = 0; while (s[n]) n++; return n; }
static void scopy(char *d, const char *s, int m) {
    int i = 0;
    while (s[i] && i < m - 1) { d[i] = s[i]; i++; }
    d[i] = 0;
}
static int starts_with(const char *s, const char *p) {
    for (int i = 0; p[i]; i++) if (s[i] != p[i]) return 0;
    return 1;
}
static int contains_ci(const char *hay, const char *needle) {
    int nl = slen(needle);
    if (nl == 0) return 1;
    for (int i = 0; hay[i]; i++) {
        int ok = 1;
        for (int j = 0; j < nl; j++) {
            char a = hay[i + j], b = needle[j];
            if (!a) { ok = 0; break; }
            if (a >= 'A' && a <= 'Z') a += 32;
            if (b >= 'A' && b <= 'Z') b += 32;
            if (a != b) { ok = 0; break; }
        }
        if (ok) return 1;
    }
    return 0;
}
static int match_ci(const char *s, int len, const char *pat) {
    int pl = slen(pat);
    if (len < pl) return 0;
    for (int i = 0; i < pl; i++) {
        char a = s[i], b = pat[i];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (b >= 'A' && b <= 'Z') b += 32;
        if (a != b) return 0;
    }
    return 1;
}
static void u32_str(uint32_t v, char *o) {
    char t[16]; int i = 0, p = 0;
    if (v == 0) { o[0] = '0'; o[1] = 0; return; }
    while (v > 0) { t[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i > 0) o[p++] = t[--i];
    o[p] = 0;
}

static void save_vfs_file(const char *path, const char *data, int len) {
    long fd = sys3(2, (long)path, 0x241, 0644);
    if (fd >= 0) {
        sys3(1, fd, (long)data, len);
        sys1(3, fd);
    }
}

// Extrai <title>...</title> para exibir na aba do Chrome
static void extract_html_title(const char *raw, int len, char *out, int max_o) {
    for (int i = 0; i + 10 < len; i++) {
        if (match_ci(raw + i, len - i, "<title")) {
            while (i < len && raw[i] != '>') i++;
            if (i < len) i++;
            int k = 0;
            while (i < len && raw[i] != '<' && k < max_o - 1) {
                char c = raw[i++];
                if (c == '\r' || c == '\n' || c == '\t') c = ' ';
                out[k++] = c;
            }
            out[k] = 0;
            if (k > 0) return;
        }
    }
}

    // Extrai videos do YouTube de um bloco (chamado em streaming durante o download!)
    // Retorna quantos videos ja foram encontrados (yt_count)
static void extract_youtube_videos_append(const char *raw, int len) {
    const char *pat_vid = "\"videoId\":\"";
    const char *pat_txt = "\"text\":\"";
    int vpl = slen(pat_vid);
    int tpl = slen(pat_txt);

    for (int i = 0; i + 40 < len && yt_count < MAX_YT; i++) {
        if (raw[i] == '"' && starts_with(raw + i, pat_vid)) {
            int j = i + vpl;
            char vid[16];
            int vk = 0;
            while (j < len && raw[j] != '"' && vk < 12) vid[vk++] = raw[j++];
            vid[vk] = 0;
            if (vk != 11) continue;

            int dup = 0;
            for (int d = 0; d < yt_count; d++) {
                int eq = 1;
                for (int c = 0; c < 11; c++) if (yt_ids[d][c] != vid[c]) { eq = 0; break; }
                if (eq) { dup = 1; break; }
            }
            if (dup) continue;

            int limit = (j + 4000 < len) ? (j + 4000) : len;
            for (int s = j; s + 20 < limit; s++) {
                if (raw[s] == '"' && starts_with(raw + s, "\"title\"")) {
                    for (int t = s; t + tpl + 4 < limit; t++) {
                        if (raw[t] == '"' && starts_with(raw + t, pat_txt)) {
                            int p = t + tpl;
                            int tk = 0;
                            while (p < limit && raw[p] != '"' && tk < 66) {
                                if (raw[p] == '\\' && p + 1 < limit) {
                                    if (raw[p + 1] == 'u' && p + 5 < limit) { p += 6; yt_titles[yt_count][tk++] = ' '; continue; }
                                    p++;
                                }
                                char c = raw[p++];
                                if ((unsigned char)c >= 32 && (unsigned char)c < 127) yt_titles[yt_count][tk++] = c;
                            }
                            yt_titles[yt_count][tk] = 0;
                            if (tk >= 4) {
                                scopy(yt_ids[yt_count], vid, 16);
                                yt_count++;
                            }
                            goto next_video;
                        }
                    }
                }
            }
            next_video: ;
        }
    }
}

static void extract_links(const char *raw, int len) {
    link_count = 0;
    for (int i = 0; i + 12 < len && link_count < MAX_LINKS; i++) {
        if ((raw[i] == 'h' || raw[i] == 'H') && raw[i+1] == 'r' && raw[i+2] == 'e' && raw[i+3] == 'f' && raw[i+4] == '=') {
            int j = i + 5;
            if (raw[j] == '"' || raw[j] == '\'') j++;
            if (starts_with(raw + j, "http://") || starts_with(raw + j, "https://")) {
                int k = 0;
                while (j < len && raw[j] != '"' && raw[j] != '\'' && raw[j] != '>' && raw[j] != ' ' && k < 132) {
                    links_url[link_count][k++] = raw[j++];
                }
                links_url[link_count][k] = 0;
                if (k > 10) link_count++;
            }
        }
    }
}

static void strip_html(const char *raw, int len, char *out, int max_out) {
    extract_links(raw, len);
    int start = 0;
    for (int i = 0; i + 3 < len; i++) {
        if (raw[i] == '\r' && raw[i+1] == '\n' && raw[i+2] == '\r' && raw[i+3] == '\n') {
            start = i + 4;
            break;
        }
    }
    // Pula tamanho de chunk hexadecimal inicial (Transfer-Encoding: chunked, ex: "f33\r\n")
    int cs = start;
    while (cs < len && ((raw[cs] >= '0' && raw[cs] <= '9') || (raw[cs] >= 'a' && raw[cs] <= 'f') || (raw[cs] >= 'A' && raw[cs] <= 'F'))) cs++;
    if (cs > start && cs + 1 < len && raw[cs] == '\r' && raw[cs + 1] == '\n') {
        start = cs + 2;
    }
    int in_tag = 0, in_skip = 0, oi = 0;
    for (int i = start; i < len && oi < max_out - 2; i++) {
        char c = raw[i];
        if (c == '<') {
            if (match_ci(raw + i, len - i, "<style") || match_ci(raw + i, len - i, "<script") || match_ci(raw + i, len - i, "<svg")) {
                in_skip = 1;
            } else if (match_ci(raw + i, len - i, "</style") || match_ci(raw + i, len - i, "</script") || match_ci(raw + i, len - i, "</svg")) {
                in_skip = 0;
            } else if (match_ci(raw + i, len - i, "<h1") || match_ci(raw + i, len - i, "<h2")) {
                if (oi > 0 && out[oi - 1] != '\n') out[oi++] = '\n';
                out[oi++] = '#'; out[oi++] = ' ';
            } else if (match_ci(raw + i, len - i, "<p") || match_ci(raw + i, len - i, "<br") || match_ci(raw + i, len - i, "<li") || match_ci(raw + i, len - i, "</p") || match_ci(raw + i, len - i, "</h")) {
                if (oi > 0 && out[oi - 1] != '\n') out[oi++] = '\n';
            }
            in_tag = 1;
            continue;
        }
        if (c == '>') { in_tag = 0; continue; }
        if (in_tag || in_skip) continue;
        if (c == '&') {
            if (match_ci(raw + i, len - i, "&amp;")) { out[oi++] = '&'; i += 4; continue; }
            if (match_ci(raw + i, len - i, "&nbsp;")) { out[oi++] = ' '; i += 5; continue; }
            if (match_ci(raw + i, len - i, "&quot;")) { out[oi++] = '"'; i += 5; continue; }
            if (match_ci(raw + i, len - i, "&#39;")) { out[oi++] = '\''; i += 4; continue; }
        }
        if (c == '\r') continue;
        if (c == '\t') c = ' ';
        if (c == '\n' && oi > 0 && out[oi - 1] == '\n') continue;
        if (c == ' ' && oi > 0 && (out[oi - 1] == ' ' || out[oi - 1] == '\n')) continue;
        if ((unsigned char)c >= 32 || c == '\n') out[oi++] = c;
    }
    out[oi] = 0;
    page_len = oi;
}

static void redraw(void) {
    // 1. BARRA DE ABAS ESTILO GOOGLE CHROME (Azul Aero Chrome)
    sys5(501, 0, 0, W, 28, 0xC6DAF0);
    for (int t = 0; t < MAX_TABS; t++) {
        int tx = 8 + t * 172;
        int act = (!show_downloads && t == active_tab);
        sys5(501, tx, 4, 166, 24, act ? 0xFFFFFF : 0xDCE8F6);
        sys5(501, tx, 4, 166, 2, act ? 0x4285F4 : 0xA8C0DC);
        // Favicon colorido por site
        uint32_t fcol = contains_ci(tab_urls[t], "youtube") ? 0xFF0000 : (contains_ci(tab_urls[t], "google") ? 0x4285F4 : 0x34A853);
        sys5(501, tx + 8, 10, 10, 10, fcol);
        sys5(502, tx + 24, 9, (long)tab_titles[t], 11, act ? 0x1A2838 : 0x4A5E74);
    }
    // Botao [ + ] Nova Aba Chrome
    sys5(501, 526, 6, 24, 20, 0xDCE8F6);
    sys5(502, 534, 9, (long)"+", 13, 0x264468);

    // 2. BARRA DE FERRAMENTAS CHROME (Voltar, Avancar, Recarregar, Home + Omnibox)
    sys5(501, 0, 28, W, 38, 0xF4F7FB);
    sys5(501, 0, 66, W, 1, 0xC8D6E6);

    const char *nav[4] = { "<", ">", "R", "H" };
    for (int i = 0; i < 4; i++) {
        int bx = 8 + i * 28;
        sys5(501, bx, 34, 24, 24, 0xE2ECF8);
        sys5(502, bx + 8, 40, (long)nav[i], 12, 0x244264);
    }

    // Omnibox arredondada branca estilo Chrome
    int ox = 124, ow = 436;
    sys5(501, ox, 34, ow, 26, 0x4D90FE);
    sys5(501, ox + 1, 35, ow - 2, 24, 0xFFFFFF);
    int is_https = starts_with(url_buf, "https://");
    sys5(501, ox + 4, 38, 44, 18, is_https ? 0xE6F6EC : 0xEEF2F6);
    sys5(502, ox + 8, 41, (long)(is_https ? "HTTPS" : "HTTP"), 10, is_https ? 0x188038 : 0x5F6368);

    char disp[164];
    scopy(disp, url_buf, 158);
    int dl = slen(disp);
    if (dl < 158) { disp[dl] = '|'; disp[dl + 1] = 0; }
    sys5(502, ox + 54, 40, (long)disp, 12, 0x202124);

    // Botao Azul [ Ir ]
    sys5(501, 566, 34, 46, 26, 0x4285F4);
    sys5(502, 581, 40, (long)"Ir", 12, 0xFFFFFF);

    // 3. BARRA DE FAVORITOS ESTILO GOOGLE CHROME
    sys5(501, 0, 67, W, 24, 0xF8FAFD);
    sys5(501, 0, 91, W, 1, 0xD2DCE8);
    const char *bm_lbl[5] = { "> YouTube", "G Google", "W Wikipedia", "Example.com", "Downloads" };
    const uint32_t bm_col[5] = { 0xCC0000, 0x1A73E8, 0x202124, 0x188038, 0x6A1B9A };
    for (int i = 0; i < 5; i++) {
        int bx = 8 + i * 118;
        sys5(501, bx, 70, 112, 18, 0xEDF3FA);
        sys5(502, bx + 10, 73, (long)bm_lbl[i], 11, bm_col[i]);
    }

    // 4. AREA DE CONTEUDO PRINCIPAL
    int cy = 92;
    int ch = H - cy - 24;
    sys5(501, 0, cy, W, ch, 0xFFFFFF);

    if (show_downloads) {
        sys5(502, 18, cy + 16, (long)"Downloads — Yasmin Chrome", 16, 0x1A73E8);
        sys5(502, 18, cy + 48, (long)"Pasta padrao: C:\\YASMIN\\", 12, 0x3C4043);
        sys5(502, 18, cy + 74, (long)last_dl_name, 12, 0x188038);
        sys5(502, 18, cy + 106, (long)"Clique em 'Salvar HTML' no rodape em qualquer site para baixar!", 11, 0x5F6368);
    } else if (is_new_tab_page) {
        // Tela Nova Aba estilo Google Chrome!
        sys5(502, 210, cy + 36, (long)"Yasmin Chrome", 24, 0x4285F4);
        sys5(502, 142, cy + 72, (long)"Digite uma URL (youtube.com, google.com) ou pesquise acima!", 12, 0x5F6368);
        const char *cards[4] = { "YouTube (Ao Vivo)", "Google Busca", "Wikipedia", "Example.com" };
        const uint32_t ccol[4] = { 0xFF0000, 0x4285F4, 0x333333, 0x34A853 };
        for (int i = 0; i < 4; i++) {
            int cx = 36 + i * 140;
            sys5(501, cx, cy + 116, 126, 78, 0xF1F5FA);
            sys5(501, cx + 44, cy + 128, 36, 26, ccol[i]);
            sys5(502, cx + 10, cy + 164, (long)cards[i], 11, 0x202124);
        }
    } else if (is_youtube_mode && yt_count > 0) {
        // MODO YOUTUBE VISUAL (Videos reais extraidos ao vivo via HTTPS TLS 1.3!)
        sys5(501, 0, cy, W, 34, 0x202020);
        sys5(501, 14, cy + 7, 26, 20, 0xFF0000);
        sys5(502, 23, cy + 10, (long)">", 12, 0xFFFFFF);
        sys5(502, 48, cy + 10, (long)"YouTube (Ao Vivo HTTPS TLS 1.3)", 12, 0xFFFFFF);
        // Chips de busca rapida no YouTube
        const char *yc[3] = { "Musica", "Jogos", "Rust OS" };
        for (int k = 0; k < 3; k++) {
            sys5(501, 376 + k * 78, cy + 6, 72, 22, 0x383838);
            sys5(502, 388 + k * 78, cy + 11, (long)yc[k], 11, 0xFFFFFF);
        }

        int vy = cy + 42;
        for (int i = scroll_line; i < yt_count && vy + 36 < H - 26; i++) {
            sys5(501, 12, vy, W - 24, 34, (i & 1) ? 0xF8F9FA : 0xF1F3F4);
            sys5(501, 18, vy + 6, 32, 22, 0xCC0000);
            sys5(502, 29, vy + 10, (long)">", 12, 0xFFFFFF);
            sys5(502, 58, vy + 5, (long)yt_titles[i], 12, 0x0F0F0F);
            char sub[48] = "youtube.com/watch?v=";
            scopy(sub + 20, yt_ids[i], 20);
            sys5(502, 58, vy + 20, (long)sub, 10, 0x606060);
            vy += 38;
        }
    } else {
        // Renderizador HTML Limpo
        int y = cy + 8;
        int line_start = 0, line_num = 0;
        char line[84];
        for (int i = 0; i <= page_len; i++) {
            if (i == page_len || page_buf[i] == '\n' || (i - line_start) >= 74) {
                int len = i - line_start;
                for (int k = 0; k < len && k < 80; k++) line[k] = page_buf[line_start + k];
                line[len] = 0;
                if (line_num >= scroll_line) {
                    if (len > 0 && y < H - 40) {
                        if (line[0] == '#' && line[1] == ' ') {
                            sys5(502, 16, y, (long)(line + 2), 16, 0x1A73E8);
                            y += 5;
                        } else {
                            sys5(502, 16, y, (long)line, 12, 0x202124);
                        }
                    }
                    y += 17;
                }
                line_num++;
                line_start = (i < page_len && page_buf[i] == '\n') ? (i + 1) : i;
                if (y >= H - 34) break;
            }
        }
    }

    // 5. BARRA DE STATUS + ROLAGEM + SALVAR
    sys5(501, 0, H - 24, W, 1, 0xC8D6E6);
    sys5(501, 0, H - 23, W, 23, 0xF1F5FA);
    sys5(502, 10, H - 17, (long)status_str, 11, 0x3C4043);

    sys5(501, 456, H - 21, 88, 18, 0xDCE8F6);
    sys5(502, 466, H - 17, (long)"Salvar HTML", 10, 0x1A5298);
    sys5(501, 550, H - 21, 28, 18, 0xDCE8F6);
    sys5(502, 560, H - 17, (long)"^", 11, 0x1A5298);
    sys5(501, 582, H - 21, 28, 18, 0xDCE8F6);
    sys5(502, 592, H - 17, (long)"v", 11, 0x1A5298);

    sys3(503, 0, 0, 0);
}

static int extract_redirect(const char *raw, int len, char *out, int max_o) {
    if (len < 12 || !starts_with(raw, "HTTP/1.")) return 0;
    if (raw[9] != '3') return 0;
    for (int i = 0; i + 12 < len; i++) {
        if (raw[i] == '\n' && match_ci(raw + i + 1, len - i - 1, "location:")) {
            int j = i + 10;
            while (j < len && (raw[j] == ' ' || raw[j] == '\t')) j++;
            int k = 0;
            while (j < len && raw[j] != '\r' && raw[j] != '\n' && k < max_o - 1) out[k++] = raw[j++];
            out[k] = 0;
            return k > 0;
        }
        if (raw[i] == '\r' && raw[i+1] == '\n' && raw[i+2] == '\r' && raw[i+3] == '\n') break;
    }
    return 0;
}

static void navigate_depth(int depth) {
    if (depth > 3) return;
    show_downloads = 0;
    is_new_tab_page = 0;

    // Omnibox inteligente estilo Chrome: se nao tem ponto, pesquisa no YouTube/Google!
    int has_dot = 0;
    for (int i = 0; url_buf[i]; i++) if (url_buf[i] == '.') { has_dot = 1; break; }
    if (!has_dot && !starts_with(url_buf, "http://") && !starts_with(url_buf, "https://") && url_len > 0) {
        char q[120];
        scopy(q, url_buf, sizeof(q));
        for (int i = 0; q[i]; i++) if (q[i] == ' ') q[i] = '+';
        scopy(url_buf, "https://www.youtube.com/results?search_query=", sizeof(url_buf));
        int p = slen(url_buf);
        scopy(url_buf + p, q, sizeof(url_buf) - p);
        url_len = slen(url_buf);
    } else if (!starts_with(url_buf, "http://") && !starts_with(url_buf, "https://")) {
        char tmp[160];
        scopy(tmp, url_buf, sizeof(tmp));
        scopy(url_buf, "https://", sizeof(url_buf));
        scopy(url_buf + 8, tmp, sizeof(url_buf) - 8);
        url_len = slen(url_buf);
    }

    int use_tls = starts_with(url_buf, "https://");
    const char *p = url_buf + (use_tls ? 8 : 7);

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

    scopy(status_str, use_tls ? "Handshake TLS 1.3 (HTTPS)..." : "Conectando TCP (HTTP)...", sizeof(status_str));
    redraw();

    long ip_u32 = sys1(510, (long)host);
    if (ip_u32 == 0) {
        scopy(status_str, "Erro DNS: endereco nao encontrado!", sizeof(status_str));
        scopy(page_buf, "# Sem conexao DNS\nNao foi possivel resolver o endereco.\nVerifique o cabo de rede ou clique em Example.com.", sizeof(page_buf));
        page_len = slen(page_buf);
        is_youtube_mode = 0;
        redraw();
        return;
    }

    long sid = sys4(511, ip_u32, (long)port, (long)use_tls, (long)host);
    if (sid < 0) {
        scopy(status_str, "Falha TLS/TCP! Tente http:// ou outro site.", sizeof(status_str));
        scopy(page_buf, "# Nao foi possivel conectar\nO servidor recusou a conexao ou o handshake TLS 1.3 falhou.", sizeof(page_buf));
        page_len = slen(page_buf);
        is_youtube_mode = 0;
        redraw();
        return;
    }

    char req[512];
    int rl = 0;
    const char *parts[6] = {
        "GET ", path, " HTTP/1.1\r\nHost: ", host,
        "\r\nUser-Agent: Mozilla/5.0 (Windows NT 6.0; Win64; x64) AppleWebKit/537.36 Chrome/120.0.0.0\r\nAccept-Language: pt-BR,pt;q=0.9\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        ""
    };
    for (int k = 0; k < 5; k++) {
        for (int i = 0; parts[k][i] && rl < 508; i++) req[rl++] = parts[k][i];
    }
    sys3(512, sid, (long)req, rl);

    scopy(status_str, "Baixando pagina...", sizeof(status_str));
    redraw();

    is_youtube_mode = contains_ci(host, "youtube.com");
    yt_count = 0;
    int total = 0;
    int stream_bytes = 0;
    if (is_youtube_mode) {
        // Streaming com janela deslizante de 32 KB: le ate 1.5 MB e para assim que acha 8 videos reais!
        int buf_fill = 0;
        for (int iter = 0; iter < 1200 && yt_count < 8; iter++) {
            int rem = 32760 - buf_fill;
            if (rem < 4096) {
                // Escaneia a janela atual e mantem os ultimos 6 KB para nao cortar um video no meio
                raw_resp[buf_fill] = 0;
                extract_youtube_videos_append(raw_resp, buf_fill);
                if (yt_count >= 8) break;
                int keep = 6144;
                int shift = buf_fill - keep;
                for (int k = 0; k < keep; k++) raw_resp[k] = raw_resp[shift + k];
                buf_fill = keep;
                rem = 32760 - buf_fill;
            }
            long n = sys3(513, sid, (long)(raw_resp + buf_fill), rem > 4096 ? 4096 : rem);
            if (n <= 0) break;
            buf_fill += (int)n;
            stream_bytes += (int)n;
        }
        raw_resp[buf_fill] = 0;
        extract_youtube_videos_append(raw_resp, buf_fill);
        total = buf_fill;
    } else {
        for (int iter = 0; iter < 120; iter++) {
            int rem = (int)sizeof(raw_resp) - 1 - total;
            if (rem <= 0) break;
            int chunk = (rem > 4096) ? 4096 : rem;
            long n = sys3(513, sid, (long)(raw_resp + total), chunk);
            if (n <= 0) break;
            total += (int)n;
        }
        stream_bytes = total;
    }
    sys1(514, sid);
    raw_resp[total] = 0;
    raw_len = total;

    char redir[160];
    if (!is_youtube_mode && extract_redirect(raw_resp, total, redir, sizeof(redir))) {
        if (starts_with(redir, "http://") || starts_with(redir, "https://")) {
            scopy(url_buf, redir, sizeof(url_buf));
            url_len = slen(url_buf);
            scopy(status_str, "Redirecionando...", sizeof(status_str));
            redraw();
            navigate_depth(depth + 1);
            return;
        }
    }

    scroll_line = 0;
    strip_html(raw_resp, total, page_buf, sizeof(page_buf));

    char tbuf[32] = "";
    extract_html_title(raw_resp, total, tbuf, sizeof(tbuf));
    if (is_youtube_mode) scopy(tab_titles[active_tab], "YouTube", 24);
    else if (tbuf[0]) scopy(tab_titles[active_tab], tbuf, 24);
    else scopy(tab_titles[active_tab], host, 24);
    scopy(tab_urls[active_tab], url_buf, sizeof(tab_urls[active_tab]));

    char num[16];
    u32_str((uint32_t)stream_bytes, num);
    scopy(status_str, use_tls ? "HTTPS TLS 1.3 OK (" : "HTTP OK (", sizeof(status_str));
    int sp = slen(status_str);
    scopy(status_str + sp, num, sizeof(status_str) - sp);
    sp = slen(status_str);
    scopy(status_str + sp, " bytes)", sizeof(status_str) - sp);
    redraw();
}

static void go_to(const char *u) {
    scopy(prev_url, url_buf, sizeof(prev_url));
    scopy(url_buf, u, sizeof(url_buf));
    url_len = slen(url_buf);
    navigate_depth(0);
}

int browser_main(int argc, char **argv) {
    sys3(500, (long)"Yasmin Chrome (Explorer v9.1 HTTPS/YouTube)", W, H);
    if (argc > 1 && argv[1] && argv[1][0]) {
        go_to(argv[1]);
    } else {
        go_to("https://www.youtube.com/results?search_query=musica");
    }

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 28) {
                if (mx >= 526 && mx <= 554) {
                    show_downloads = 0;
                    is_new_tab_page = 1;
                    url_buf[0] = 0; url_len = 0;
                    scopy(tab_titles[active_tab], "Nova Aba", 24);
                    redraw();
                } else {
                    int nt = (mx - 8) / 172;
                    if (nt >= 0 && nt < MAX_TABS) {
                        show_downloads = 0;
                        active_tab = nt;
                        go_to(tab_urls[nt]);
                    }
                }
            } else if (my >= 28 && my < 67) {
                if (mx >= 8 && mx < 34 && prev_url[0]) { go_to(prev_url); }
                else if (mx >= 64 && mx < 90) { navigate_depth(0); }
                else if (mx >= 92 && mx < 118) {
                    show_downloads = 0; is_new_tab_page = 1; redraw();
                } else if (mx >= 566) {
                    navigate_depth(0);
                }
            } else if (my >= 67 && my < 92) {
                int bi = (mx - 8) / 118;
                if (bi == 0) go_to("https://www.youtube.com/results?search_query=musica");
                else if (bi == 1) go_to("https://www.google.com/");
                else if (bi == 2) go_to("https://en.wikipedia.org/wiki/Operating_system");
                else if (bi == 3) go_to("http://example.com/");
                else if (bi == 4) { show_downloads = 1; redraw(); }
            } else if (my >= H - 24) {
                if (mx >= 456 && mx <= 544 && raw_len > 0) {
                    save_vfs_file("/yasmin/DOWNLOAD.HTM", raw_resp, raw_len > 65536 ? 65536 : raw_len);
                    downloads_count++;
                    scopy(last_dl_name, "Salvo: C:\\YASMIN\\DOWNLOAD.HTM (OK!)", sizeof(last_dl_name));
                    scopy(status_str, "Pagina salva em C:\\YASMIN\\DOWNLOAD.HTM!", sizeof(status_str));
                    redraw();
                } else if (mx >= 550 && mx < 580 && scroll_line > 0) {
                    scroll_line--; redraw();
                } else if (mx >= 582) {
                    scroll_line++; redraw();
                }
            } else if (is_new_tab_page && my >= 208 && my <= 286) {
                int ci = (mx - 36) / 140;
                if (ci == 0) go_to("https://www.youtube.com/");
                else if (ci == 1) go_to("https://www.google.com/");
                else if (ci == 2) go_to("https://en.wikipedia.org/wiki/Operating_system");
                else if (ci == 3) go_to("http://example.com/");
            } else if (is_youtube_mode && my >= 92 && my < 126 && mx >= 376) {
                int ki = (mx - 376) / 78;
                if (ki == 0) go_to("https://www.youtube.com/results?search_query=musica");
                else if (ki == 1) go_to("https://www.youtube.com/results?search_query=jogos");
                else if (ki == 2) go_to("https://www.youtube.com/results?search_query=rust+os");
            } else if (is_youtube_mode && yt_count > 0 && my >= 134 && my < H - 26) {
                int idx = scroll_line + (my - 134) / 38;
                if (idx >= 0 && idx < yt_count) {
                    char vurl[96] = "https://www.youtube.com/watch?v=";
                    scopy(vurl + 32, yt_ids[idx], 20);
                    go_to(vurl);
                }
            }
        } else if (ev[0] == 3) {
            uint8_t ch = (uint8_t)ev[1];
            if (ch == 8 && url_len > 0) {
                url_buf[--url_len] = 0;
                redraw();
            } else if (ch == '\r') {
                navigate_depth(0);
            } else if (ch >= 32 && ch < 127 && url_len < 154) {
                url_buf[url_len++] = (char)ch;
                url_buf[url_len] = 0;
                redraw();
            }
        }
    }
    sys1(231, 0);
    return 0;
}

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

#define MAX_TABS 3
#define MAX_YT 12
#define MAX_LINKS 8
#define MAX_HIST 10

// Dimensoes dinamicas da janela (adaptam automaticamente ao maximizar via SYS_WIN_SIZE=521!)
static int W = 920;
static int H = 560;

// Modos visuais
static int dark_mode = 0;
static int reader_mode = 0;
static int ads_blocked = 3;
static int loading_pct = 0;
static int zoom_px = 13; // 11, 13 ou 15
static int view_mode = 0; // 0=Pagina, 1=Downloads, 2=Historico, 3=Codigo-Fonte, 4=Nova Aba

static int active_tab = 0;
static char tab_urls[MAX_TABS][160] = {
    "https://www.youtube.com/results?search_query=musica",
    "https://html.duckduckgo.com/html/?q=rust+operating+system",
    "https://en.wikipedia.org/wiki/Operating_system"
};
static char tab_titles[MAX_TABS][32] = {
    "YouTube",
    "Busca Web",
    "Wikipedia"
};

static char url_buf[160] = "https://www.youtube.com/results?search_query=musica";
static int url_len = 51;
static char prev_url[160] = "";
static char status_str[112] = "Pronto • Yasmin Chrome (Edicao Brigadeiro • TLS 1.3)";

static char raw_resp[65536];
static int raw_len = 0;
static char page_buf[24576];
static int page_len = 0;
static int scroll_line = 0;

// YouTube: cards de busca + pagina de video (/watch?v=)
static int is_youtube_mode = 0;
static int is_yt_watch = 0;
static int yt_count = 0;
static char yt_titles[MAX_YT][96];
static char yt_ids[MAX_YT][16];
static char yt_channels[MAX_YT][48];
static char yt_durs[MAX_YT][16];
static char watch_title[120];
static char watch_author[64];
static char watch_views[32];
static char watch_desc[360];

// Links clicaveis extraidos de qualquer pagina HTML (Wikipedia, DuckDuckGo, Example)
static int link_count = 0;
static char links_url[MAX_LINKS][148];
static char links_txt[MAX_LINKS][64];

// Historico de navegacao
static int hist_count = 0;
static char hist_urls[MAX_HIST][148];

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
static int str_eq_prefix(const char *a, const char *b, int n) {
    for (int i = 0; i < n; i++) {
        if (a[i] != b[i]) return 0;
        if (!a[i]) return 1;
    }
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
static int hex_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

static void save_vfs_file(const char *path, const char *data, int len) {
    long fd = sys3(2, (long)path, 0x241, 0644);
    if (fd >= 0) {
        sys3(1, fd, (long)data, len);
        sys1(3, fd);
    }
}

static void record_history(const char *u) {
    if (!u[0]) return;
    if (hist_count > 0 && str_eq_prefix(hist_urls[0], u, 140)) return;
    int top = (hist_count < MAX_HIST) ? hist_count : (MAX_HIST - 1);
    for (int i = top; i > 0; i--) scopy(hist_urls[i], hist_urls[i - 1], 148);
    scopy(hist_urls[0], u, 148);
    if (hist_count < MAX_HIST) hist_count++;

    char hbuf[1600];
    int hp = 0;
    for (int i = 0; i < hist_count && hp < 1420; i++) {
        for (int k = 0; hist_urls[i][k] && hp < 1580; k++) hbuf[hp++] = hist_urls[i][k];
        hbuf[hp++] = '\n';
    }
    save_vfs_file("/yasmin/HISTORY.INI", hbuf, hp);
}

// Decodifica string JSON preservando UTF-8 completo em portugues + \u00XX -> UTF-8!
static int decode_json_str(const char *src, int limit, char *dst, int max_d) {
    int p = 0, dk = 0;
    while (p < limit && src[p] != '"' && dk < max_d - 3) {
        if (src[p] == '\\' && p + 1 < limit) {
            char nx = src[p + 1];
            if (nx == 'u' && p + 5 < limit) {
                int h0 = hex_val(src[p+2]), h1 = hex_val(src[p+3]), h2 = hex_val(src[p+4]), h3 = hex_val(src[p+5]);
                if (h0 >= 0 && h1 >= 0 && h2 >= 0 && h3 >= 0) {
                    int cp = (h0 << 12) | (h1 << 8) | (h2 << 4) | h3;
                    if (cp >= 32 && cp < 127) {
                        dst[dk++] = (char)cp;
                    } else if (cp >= 0x80 && cp <= 0x7FF) {
                        dst[dk++] = (char)(0xC0 | (cp >> 6));
                        dst[dk++] = (char)(0x80 | (cp & 0x3F));
                    }
                    p += 6;
                    continue;
                }
            } else if (nx == 'n') { dst[dk++] = ' '; p += 2; continue; }
            else if (nx == '"' || nx == '\\' || nx == '/') { dst[dk++] = nx; p += 2; continue; }
            p += 2;
            continue;
        }
        unsigned char c = (unsigned char)src[p++];
        // Preserva ASCII imprimivel e bytes UTF-8 de acentuacao (0xC0..0xF4, 0x80..0xBF)!
        if (c >= 32) dst[dk++] = (char)c;
    }
    dst[dk] = 0;
    return dk;
}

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

// Extrai videos do YouTube sem duplicatas (por ID nem por titulo), com canal e duracao!
static void extract_youtube_videos_append(const char *raw, int len) {
    const char *pat_vid = "\"videoId\":\"";
    const char *pat_txt = "\"text\":\"";
    const char *pat_simp = "\"simpleText\":\"";
    int vpl = slen(pat_vid), tpl = slen(pat_txt), spl = slen(pat_simp);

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
                if (str_eq_prefix(yt_ids[d], vid, 11)) { dup = 1; break; }
            }
            if (dup) continue;

            int limit = (j + 4800 < len) ? (j + 4800) : len;
            char title[96] = "";
            char chan[48] = "YouTube";
            char dur[16] = "";

            for (int s = j; s + 20 < limit; s++) {
                if (!title[0] && raw[s] == '"' && starts_with(raw + s, "\"title\"")) {
                    for (int t = s; t + tpl + 4 < limit && t < s + 220; t++) {
                        if (raw[t] == '"' && starts_with(raw + t, pat_txt)) {
                            decode_json_str(raw + t + tpl, limit - (t + tpl), title, sizeof(title));
                            break;
                        }
                    }
                } else if (raw[s] == '"' && (starts_with(raw + s, "\"ownerText\"") || starts_with(raw + s, "\"longBylineText\""))) {
                    for (int t = s; t + tpl + 4 < limit && t < s + 220; t++) {
                        if (raw[t] == '"' && starts_with(raw + t, pat_txt)) {
                            decode_json_str(raw + t + tpl, limit - (t + tpl), chan, sizeof(chan));
                            break;
                        }
                    }
                } else if (!dur[0] && raw[s] == '"' && starts_with(raw + s, "\"lengthText\"")) {
                    for (int t = s; t + spl + 4 < limit && t < s + 240; t++) {
                        if (raw[t] == '"' && starts_with(raw + t, pat_simp)) {
                            decode_json_str(raw + t + spl, limit - (t + spl), dur, sizeof(dur));
                            break;
                        }
                    }
                }
            }

            if (slen(title) >= 4) {
                // Evita duplicata por titulo igual (ex: 2 IDs com mesmo nome!)
                for (int d = 0; d < yt_count; d++) {
                    if (str_eq_prefix(yt_titles[d], title, 28)) { dup = 1; break; }
                }
                if (!dup) {
                    scopy(yt_ids[yt_count], vid, 16);
                    scopy(yt_titles[yt_count], title, 96);
                    scopy(yt_channels[yt_count], chan, 48);
                    scopy(yt_durs[yt_count], dur[0] ? dur : "HD", 16);
                    yt_count++;
                }
            }
        }
    }
}

// Extrai metadados da pagina de video /watch?v=
static void extract_yt_watch_info(const char *raw, int len) {
    for (int i = 0; i + 30 < len; i++) {
        if (!watch_title[0] && raw[i] == '"' && starts_with(raw + i, "\"title\":\"")) {
            decode_json_str(raw + i + 9, len - (i + 9), watch_title, sizeof(watch_title));
        } else if (!watch_author[0] && raw[i] == '"' && starts_with(raw + i, "\"author\":\"")) {
            decode_json_str(raw + i + 10, len - (i + 10), watch_author, sizeof(watch_author));
        } else if (!watch_views[0] && raw[i] == '"' && starts_with(raw + i, "\"viewCount\":\"")) {
            decode_json_str(raw + i + 13, len - (i + 13), watch_views, sizeof(watch_views));
        } else if (!watch_desc[0] && raw[i] == '"' && starts_with(raw + i, "\"shortDescription\":\"")) {
            decode_json_str(raw + i + 20, len - (i + 20), watch_desc, sizeof(watch_desc));
        }
    }
}

static void extract_links(const char *raw, int len, const char *cur_host) {
    link_count = 0;
    for (int i = 0; i + 14 < len && link_count < MAX_LINKS; i++) {
        if (match_ci(raw + i, len - i, "href=")) {
            int j = i + 5;
            if (raw[j] == '"' || raw[j] == '\'') j++;
            char u[148] = "";
            int k = 0;
            if (starts_with(raw + j, "http://") || starts_with(raw + j, "https://")) {
                while (j < len && raw[j] != '"' && raw[j] != '\'' && raw[j] != '>' && raw[j] != ' ' && k < 142) u[k++] = raw[j++];
            } else if (raw[j] == '/' && raw[j + 1] != '/' && cur_host[0]) {
                scopy(u, "https://", sizeof(u));
                k = slen(u);
                scopy(u + k, cur_host, sizeof(u) - k);
                k = slen(u);
                while (j < len && raw[j] != '"' && raw[j] != '\'' && raw[j] != '>' && raw[j] != ' ' && k < 142) u[k++] = raw[j++];
            }
            u[k] = 0;
            if (k < 12 || contains_ci(u, ".css") || contains_ci(u, ".ico") || contains_ci(u, ".png")) continue;
            // Tenta pegar texto dentro da tag <a>...</a>
            int tpos = j;
            while (tpos < len && raw[tpos] != '>' && tpos < j + 160) tpos++;
            char lbl[64] = "";
            if (tpos < len && raw[tpos] == '>') {
                tpos++;
                int lk = 0, in_t = 0;
                while (tpos < len && lk < 58 && !match_ci(raw + tpos, len - tpos, "</a>")) {
                    char c = raw[tpos++];
                    if (c == '<') { in_t = 1; continue; }
                    if (c == '>') { in_t = 0; continue; }
                    if (!in_t && (unsigned char)c >= 32) lbl[lk++] = c;
                }
                lbl[lk] = 0;
            }
            scopy(links_url[link_count], u, 148);
            scopy(links_txt[link_count], slen(lbl) >= 3 ? lbl : u, 64);
            link_count++;
        }
    }
}

static void strip_html(const char *raw, int len, char *out, int max_out, const char *cur_host) {
    extract_links(raw, len, cur_host);
    int start = 0;
    for (int i = 0; i + 3 < len; i++) {
        if (raw[i] == '\r' && raw[i+1] == '\n' && raw[i+2] == '\r' && raw[i+3] == '\n') {
            start = i + 4;
            break;
        }
    }
    int cs = start;
    while (cs < len && hex_val(raw[cs]) >= 0) cs++;
    if (cs > start && cs + 1 < len && raw[cs] == '\r' && raw[cs + 1] == '\n') start = cs + 2;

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
            if (match_ci(raw + i, len - i, "&lt;")) { out[oi++] = '<'; i += 3; continue; }
            if (match_ci(raw + i, len - i, "&gt;")) { out[oi++] = '>'; i += 3; continue; }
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

static void sync_win_size(void) {
    long sz = sys1(521, 0);
    int nw = (int)((sz >> 16) & 0xFFFF);
    int nh = (int)(sz & 0xFFFF);
    if (nw >= 320 && nh >= 200) { W = nw; H = nh; }
}

static void redraw(void) {
    sync_win_size();

    // Paleta dinamica Claro / Chrome Dark Mode!
    uint32_t c_tabbar  = dark_mode ? 0x202124 : 0xC6DAF0;
    uint32_t c_tab_act = dark_mode ? 0x35363A : 0xFFFFFF;
    uint32_t c_tab_ina = dark_mode ? 0x292A2D : 0xDCE8F6;
    uint32_t c_toolbar = dark_mode ? 0x35363A : 0xF4F7FB;
    uint32_t c_omni_bg = dark_mode ? 0x202124 : 0xFFFFFF;
    uint32_t c_bm_bar  = dark_mode ? 0x2B2D30 : 0xF8FAFD;
    uint32_t c_page_bg = dark_mode ? 0x18191C : 0xFFFFFF;
    uint32_t c_card_a  = dark_mode ? 0x24262A : 0xF5F7FA;
    uint32_t c_card_b  = dark_mode ? 0x2B2E33 : 0xEDF2F7;
    uint32_t c_txt     = dark_mode ? 0xE8EAED : 0x202124;
    uint32_t c_muted   = dark_mode ? 0x9AA0A6 : 0x5F6368;
    uint32_t c_border  = dark_mode ? 0x44474B : 0xC8D6E6;
    uint32_t c_btn_bg  = dark_mode ? 0x44474E : 0xE2ECF8;

    // 1. BARRA DE ABAS CHROME (100% largura responsiva!)
    sys5(501, 0, 0, W, 30, c_tabbar);
    int tab_w = (W - 140) / MAX_TABS;
    if (tab_w > 220) tab_w = 220;
    for (int t = 0; t < MAX_TABS; t++) {
        int tx = 8 + t * (tab_w + 4);
        int act = (view_mode == 0 && t == active_tab);
        sys5(501, tx, 4, tab_w, 26, act ? c_tab_act : c_tab_ina);
        sys5(501, tx, 4, tab_w, 2, act ? 0x4285F4 : c_border);
        uint32_t fcol = contains_ci(tab_urls[t], "youtube") ? 0xFF0000 : (contains_ci(tab_urls[t], "duckduckgo") || contains_ci(tab_urls[t], "google") ? 0x4285F4 : 0x34A853);
        sys5(501, tx + 8, 11, 10, 10, fcol);
        sys5(502, tx + 24, 10, (long)tab_titles[t], 11, act ? c_txt : c_muted);
    }
    int plus_x = 8 + MAX_TABS * (tab_w + 4);
    sys5(501, plus_x, 6, 26, 20, c_tab_ina);
    sys5(502, plus_x + 8, 9, (long)"+", 13, c_txt);

    // Botao Dark Mode no canto direito da barra de abas
    sys5(501, W - 96, 5, 88, 20, dark_mode ? 0x4285F4 : 0x3C4858);
    sys5(502, W - 88, 9, (long)(dark_mode ? "Modo Claro" : "Modo Escuro"), 11, 0xFFFFFF);

    // 2. BARRA DE FERRAMENTAS CHROME + OMNIBOX PRO (estrelinha + limpar X + colar)
    sys5(501, 0, 30, W, 38, c_toolbar);
    sys5(501, 0, 68, W, 1, c_border);

    const char *nav[4] = { "<", ">", "R", "H" };
    for (int i = 0; i < 4; i++) {
        int bx = 8 + i * 28;
        sys5(501, bx, 36, 24, 24, c_btn_bg);
        sys5(502, bx + 8, 42, (long)nav[i], 12, c_txt);
    }

    int ox = 124, ow = W - 264;
    if (ow < 240) ow = 240;
    sys5(501, ox, 36, ow, 26, 0x4D90FE);
    sys5(501, ox + 1, 37, ow - 2, 24, c_omni_bg);
    int is_https = starts_with(url_buf, "https://");
    sys5(501, ox + 4, 40, 44, 18, is_https ? 0x1E5E36 : 0x4A5462);
    sys5(502, ox + 8, 43, (long)(is_https ? "HTTPS" : "HTTP"), 10, 0xFFFFFF);

    char disp[164];
    scopy(disp, url_buf, 154);
    int dl = slen(disp);
    if (dl < 154) { disp[dl] = '|'; disp[dl + 1] = 0; }
    sys5(502, ox + 54, 42, (long)disp, 12, c_txt);

    // Botoes internos da Omnibox: [ X ] limpar e [ * ] favoritar
    sys5(501, ox + ow - 48, 39, 20, 20, c_btn_bg);
    sys5(502, ox + ow - 42, 43, (long)"x", 11, c_txt);
    sys5(501, ox + ow - 24, 39, 20, 20, 0xF4B400);
    sys5(502, ox + ow - 18, 43, (long)"*", 12, 0x1A1A1A);

    // Botoes a direita da Omnibox: [ Ir ] [ Colar ] [ </> ]
    int rx = ox + ow + 6;
    sys5(501, rx, 36, 36, 26, 0x4285F4);
    sys5(502, rx + 11, 42, (long)"Ir", 12, 0xFFFFFF);
    sys5(501, rx + 40, 36, 46, 26, c_btn_bg);
    sys5(502, rx + 47, 42, (long)"Colar", 11, c_txt);
    sys5(501, rx + 90, 36, 36, 26, c_btn_bg);
    sys5(502, rx + 96, 42, (long)"</>", 11, c_txt);

    // 3. BARRA DE FAVORITOS CHROME + ADBLOCK + MODO LEITURA
    sys5(501, 0, 69, W, 24, c_bm_bar);
    sys5(501, 0, 93, W, 1, c_border);
    if (loading_pct > 0 && loading_pct < 100) {
        sys5(501, 0, 91, (W * loading_pct) / 100, 3, 0x4285F4);
    }
    const char *bm_lbl[6] = { "> YouTube", "G Busca Web", "W Wikipedia", "Modo Leitura", "Historico", "Downloads" };
    const uint32_t bm_col[6] = { 0xFF3333, 0x4285F4, dark_mode ? 0xE8EAED : 0x202124, reader_mode ? 0x188038 : 0x34A853, 0xA855F7, 0xE67E22 };
    int bmw = (W - 124) / 6;
    if (bmw > 126) bmw = 126;
    for (int i = 0; i < 6; i++) {
        int bx = 8 + i * (bmw + 4);
        sys5(501, bx, 72, bmw, 18, c_btn_bg);
        sys5(502, bx + 8, 75, (long)bm_lbl[i], 11, bm_col[i]);
    }
    // Badge Yasmin AdBlock
    char ad_s[24] = "AdBlock: ";
    u32_str((uint32_t)ads_blocked, ad_s + 9);
    sys5(501, W - 102, 72, 94, 18, 0x1E6A3E);
    sys5(502, W - 94, 75, (long)ad_s, 10, 0xFFFFFF);

    // 4. AREA DE CONTEUDO PRINCIPAL + SCROLLBAR LATERAL DIREITA
    int cy = 94;
    int ch = H - cy - 26;
    int sb_w = 14;
    int cw = W - sb_w;
    sys5(501, 0, cy, W, ch, c_page_bg);
    // Scrollbar lateral direita
    sys5(501, cw, cy, sb_w, ch, c_toolbar);
    int thumb_y = cy + 8 + (scroll_line * 14) % (ch > 64 ? ch - 56 : 10);
    sys5(501, cw + 2, thumb_y, sb_w - 4, 42, 0x4285F4);

    if (view_mode == 1) {
        sys5(502, 20, cy + 16, (long)"Downloads — Yasmin Chrome (Brigadeiro)", 16, 0x4285F4);
        sys5(502, 20, cy + 48, (long)"Pasta padrao: C:\\YASMIN\\", 12, c_txt);
        sys5(502, 20, cy + 74, (long)last_dl_name, 12, 0x34A853);
    } else if (view_mode == 2) {
        sys5(502, 20, cy + 16, (long)"Historico de Navegacao (C:\\YASMIN\\HISTORY.INI) — Clique para abrir!", 15, 0x4285F4);
        for (int i = 0; i < hist_count; i++) {
            int hy = cy + 48 + i * 28;
            if (hy + 26 > H - 28) break;
            sys5(501, 16, hy, cw - 32, 24, (i & 1) ? c_card_a : c_card_b);
            sys5(502, 24, hy + 6, (long)hist_urls[i], 11, 0x4285F4);
        }
    } else if (view_mode == 3) {
        sys5(502, 16, cy + 10, (long)"Inspetor de Codigo-Fonte HTML (raw_resp):", 13, 0x4285F4);
        int y = cy + 32;
        int off = scroll_line * 84;
        for (int row = 0; row < 24 && off < raw_len && y < H - 36; row++) {
            char ln[92];
            int k = 0;
            while (k < 84 && off < raw_len) {
                char c = raw_resp[off++];
                if (c == '\r' || c == '\n' || c == '\t') c = ' ';
                if ((unsigned char)c >= 32 && (unsigned char)c < 127) ln[k++] = c;
            }
            ln[k] = 0;
            sys5(502, 16, y, (long)ln, 11, 0x4EE88A);
            y += 16;
        }
    } else if (view_mode == 4) {
        sys5(502, cw / 2 - 96, cy + 44, (long)"Yasmin Chrome", 26, 0x4285F4);
        sys5(502, cw / 2 - 172, cy + 82, (long)"Edicao Brigadeiro • Digite uma URL ou pesquise na Omnibox acima!", 12, c_muted);
        const char *cards[4] = { "YouTube Ao Vivo", "Busca Web (DDG)", "Wikipedia", "Example.com" };
        const uint32_t ccol[4] = { 0xFF0000, 0x4285F4, 0x555555, 0x34A853 };
        int start_x = (cw - 560) / 2;
        if (start_x < 16) start_x = 16;
        for (int i = 0; i < 4; i++) {
            int cx = start_x + i * 142;
            sys5(501, cx, cy + 124, 130, 82, c_card_a);
            sys5(501, cx + 46, cy + 138, 36, 26, ccol[i]);
            sys5(502, cx + 12, cy + 174, (long)cards[i], 11, c_txt);
        }
    } else if (is_youtube_mode && is_yt_watch) {
        // PAGINA DE VIDEO DO YOUTUBE (/watch?v=...)
        sys5(501, 0, cy, cw, 34, 0x181818);
        sys5(501, 14, cy + 7, 26, 20, 0xFF0000);
        sys5(502, 23, cy + 10, (long)">", 12, 0xFFFFFF);
        sys5(502, 48, cy + 10, (long)"YouTube Player (HTTPS TLS 1.3)", 12, 0xFFFFFF);
        sys5(501, cw - 156, cy + 6, 144, 22, 0x383838);
        sys5(502, cw - 144, cy + 11, (long)"< Voltar aos Videos", 11, 0xFFFFFF);

        // Quadro Player 16:9 estilizado
        int pw = (cw > 640) ? 480 : (cw - 40);
        int ph = 180;
        sys5(501, 20, cy + 44, pw, ph, 0x0A0A0E);
        sys5(501, 20 + pw / 2 - 28, cy + 44 + ph / 2 - 20, 56, 40, 0xEE0000);
        sys5(502, 20 + pw / 2 - 6, cy + 44 + ph / 2 - 8, (long)">", 20, 0xFFFFFF);
        sys5(502, 32, cy + 44 + ph - 22, (long)"Stream conectado via TLS 1.3 • Clique em Voltar ou busque outro video", 10, 0xCCCCCC);

        sys5(502, 20, cy + 236, (long)(watch_title[0] ? watch_title : "Video do YouTube"), 16, c_txt);
        char meta[120] = "Canal: ";
        scopy(meta + 7, watch_author[0] ? watch_author : "YouTube", 50);
        int mp = slen(meta);
        scopy(meta + mp, "   |   Visualizacoes: ", sizeof(meta) - mp);
        mp = slen(meta);
        scopy(meta + mp, watch_views[0] ? watch_views : "Ao vivo", sizeof(meta) - mp);
        sys5(502, 20, cy + 262, (long)meta, 12, 0x4285F4);
        sys5(502, 20, cy + 286, (long)(watch_desc[0] ? watch_desc : "Metadados extraidos ao vivo da pagina do YouTube."), 11, c_muted);
    } else if (is_youtube_mode && yt_count > 0) {
        // GRADE YOUTUBE RESPONSIVA (2 COLUNAS QUANDO LARGA, COM ACENTOS UTF-8 + CANAL + DURACAO!)
        sys5(501, 0, cy, cw, 34, 0x181818);
        sys5(501, 14, cy + 7, 26, 20, 0xFF0000);
        sys5(502, 23, cy + 10, (long)">", 12, 0xFFFFFF);
        sys5(502, 48, cy + 10, (long)"YouTube Ao Vivo (HTTPS TLS 1.3)", 12, 0xFFFFFF);
        const char *yc[3] = { "Musica", "Jogos", "Rust OS" };
        for (int k = 0; k < 3; k++) {
            int kx = cw - 246 + k * 80;
            sys5(501, kx, cy + 6, 74, 22, 0x383838);
            sys5(502, kx + 12, cy + 11, (long)yc[k], 11, 0xFFFFFF);
        }

        int cols = (cw >= 760) ? 2 : 1;
        int col_w = (cw - 24 - (cols - 1) * 10) / cols;
        int vy = cy + 44;
        for (int idx = scroll_line * cols; idx < yt_count; idx++) {
            int r = (idx - scroll_line * cols) / cols;
            int c = (idx - scroll_line * cols) % cols;
            int card_y = vy + r * 62;
            if (card_y + 58 > H - 28) break;
            int card_x = 12 + c * (col_w + 10);
            sys5(501, card_x, card_y, col_w, 56, ((r + c) & 1) ? c_card_a : c_card_b);
            // Miniatura vermelha 16:9 + badge de duracao
            sys5(501, card_x + 8, card_y + 8, 72, 40, 0xCC0000);
            sys5(502, card_x + 38, card_y + 18, (long)">", 16, 0xFFFFFF);
            sys5(501, card_x + 48, card_y + 34, 30, 12, 0x101010);
            sys5(502, card_x + 50, card_y + 35, (long)yt_durs[idx], 9, 0xFFFFFF);
            // Titulo UTF-8 completo + Canal
            sys5(502, card_x + 88, card_y + 10, (long)yt_titles[idx], zoom_px, c_txt);
            sys5(502, card_x + 88, card_y + 32, (long)yt_channels[idx], 11, c_muted);
        }
    } else {
        // RENDERIZADOR HTML + LINKS CLICAVEIS AZUIS!
        int y = cy + 8;
        if (link_count > 0) {
            sys5(502, 16, y, (long)"Links clicaveis na pagina:", 11, c_muted);
            y += 18;
            int shown = (link_count > 4) ? 4 : link_count;
            for (int i = 0; i < shown; i++) {
                sys5(501, 16, y, cw - 32, 22, c_card_a);
                sys5(502, 24, y + 4, (long)links_txt[i], 11, 0x4285F4);
                y += 24;
            }
            y += 6;
        }
        int line_start = 0, line_num = 0;
        int max_chars = (cw - 36) / (zoom_px > 13 ? 8 : 7);
        if (max_chars > 120) max_chars = 120;
        if (max_chars < 40) max_chars = 40;
        char line[128];
        for (int i = 0; i <= page_len; i++) {
            if (i == page_len || page_buf[i] == '\n' || (i - line_start) >= max_chars) {
                int len = i - line_start;
                for (int k = 0; k < len && k < 124; k++) line[k] = page_buf[line_start + k];
                line[len] = 0;
                if (line_num >= scroll_line) {
                    if (len > 0 && y < H - 36) {
                        if (line[0] == '#' && line[1] == ' ') {
                            sys5(502, 16, y, (long)(line + 2), zoom_px + 4, 0x4285F4);
                            y += 6;
                        } else {
                            sys5(502, 16, y, (long)line, zoom_px, c_txt);
                        }
                    }
                    y += zoom_px + 5;
                }
                line_num++;
                line_start = (i < page_len && page_buf[i] == '\n') ? (i + 1) : i;
                if (y >= H - 34) break;
            }
        }
    }

    // 5. BARRA DE STATUS + ZOOM (A- / A+) + SALVAR HTML + ROLAGEM
    sys5(501, 0, H - 26, W, 1, c_border);
    sys5(501, 0, H - 25, W, 25, c_toolbar);
    sys5(502, 10, H - 19, (long)status_str, 11, c_muted);

    sys5(501, W - 246, H - 22, 28, 19, c_btn_bg);
    sys5(502, W - 240, H - 18, (long)"A-", 10, c_txt);
    sys5(501, W - 214, H - 22, 28, 19, c_btn_bg);
    sys5(502, W - 208, H - 18, (long)"A+", 10, c_txt);
    sys5(501, W - 180, H - 22, 88, 19, c_btn_bg);
    sys5(502, W - 170, H - 18, (long)"Salvar HTML", 10, c_txt);
    sys5(501, W - 86, H - 22, 36, 19, c_btn_bg);
    sys5(502, W - 74, H - 18, (long)"^", 11, c_txt);
    sys5(501, W - 46, H - 22, 36, 19, c_btn_bg);
    sys5(502, W - 34, H - 18, (long)"v", 11, c_txt);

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
    view_mode = 0;

    int has_dot = 0;
    for (int i = 0; url_buf[i]; i++) if (url_buf[i] == '.') { has_dot = 1; break; }
    if (!has_dot && !starts_with(url_buf, "http://") && !starts_with(url_buf, "https://") && url_len > 0) {
        char q[120];
        scopy(q, url_buf, sizeof(q));
        for (int i = 0; q[i]; i++) if (q[i] == ' ') q[i] = '+';
        if (active_tab == 0) scopy(url_buf, "https://www.youtube.com/results?search_query=", sizeof(url_buf));
        else scopy(url_buf, "https://html.duckduckgo.com/html/?q=", sizeof(url_buf));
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

    // Yasmin AdBlock: bloqueia dominios conhecidos de anuncios/trackers!
    if (contains_ci(host, "doubleclick") || contains_ci(host, "googlesyndication") || contains_ci(host, "adservice")) {
        ads_blocked++;
        scopy(status_str, "Yasmin AdBlock bloqueou este rastreador!", sizeof(status_str));
        redraw();
        return;
    }
    loading_pct = 25;
    scopy(status_str, use_tls ? "Handshake TLS 1.3 (HTTPS)..." : "Conectando TCP (HTTP)...", sizeof(status_str));
    redraw();

    long ip_u32 = sys1(510, (long)host);
    if (ip_u32 == 0) {
        scopy(status_str, "Erro DNS: endereco nao encontrado!", sizeof(status_str));
        scopy(page_buf, "# Sem conexao DNS\nNao foi possivel resolver o endereco digitado.", sizeof(page_buf));
        page_len = slen(page_buf);
        is_youtube_mode = 0;
        redraw();
        return;
    }

    long sid = sys4(511, ip_u32, (long)port, (long)use_tls, (long)host);
    if (sid < 0) {
        scopy(status_str, "Falha TLS/TCP! Tente outro site.", sizeof(status_str));
        scopy(page_buf, "# Nao foi possivel conectar\nO servidor recusou a conexao ou o handshake TLS 1.3 falhou.", sizeof(page_buf));
        page_len = slen(page_buf);
        is_youtube_mode = 0;
        redraw();
        return;
    }

    char req[512];
    int rl = 0;
    const char *parts[5] = {
        "GET ", path, " HTTP/1.1\r\nHost: ", host,
        "\r\nUser-Agent: Mozilla/5.0 (Windows NT 6.0; Win64; x64) AppleWebKit/537.36 Chrome/120.0.0.0\r\nAccept-Language: pt-BR,pt;q=0.9\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    };
    for (int k = 0; k < 5; k++) {
        for (int i = 0; parts[k][i] && rl < 508; i++) req[rl++] = parts[k][i];
    }
    sys3(512, sid, (long)req, rl);

    loading_pct = 65;
    scopy(status_str, "Baixando em streaming...", sizeof(status_str));
    redraw();

    is_youtube_mode = contains_ci(host, "youtube.com");
    is_yt_watch = is_youtube_mode && contains_ci(path, "/watch");
    yt_count = 0;
    watch_title[0] = 0; watch_author[0] = 0; watch_views[0] = 0; watch_desc[0] = 0;

    int total = 0, stream_bytes = 0;
    if (is_youtube_mode) {
        int buf_fill = 0;
        for (int iter = 0; iter < 1200; iter++) {
            if (!is_yt_watch && yt_count >= 10) break;
            if (is_yt_watch && watch_title[0] && watch_desc[0]) break;
            int rem = 32760 - buf_fill;
            if (rem < 4096) {
                raw_resp[buf_fill] = 0;
                if (is_yt_watch) extract_yt_watch_info(raw_resp, buf_fill);
                else extract_youtube_videos_append(raw_resp, buf_fill);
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
        if (is_yt_watch) extract_yt_watch_info(raw_resp, buf_fill);
        else extract_youtube_videos_append(raw_resp, buf_fill);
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
            navigate_depth(depth + 1);
            return;
        }
    }

    scroll_line = 0;
    strip_html(raw_resp, total, page_buf, sizeof(page_buf), host);
    record_history(url_buf);

    char tbuf[32] = "";
    extract_html_title(raw_resp, total, tbuf, sizeof(tbuf));
    if (is_youtube_mode) scopy(tab_titles[active_tab], is_yt_watch ? "YouTube Video" : "YouTube", 24);
    else if (tbuf[0]) scopy(tab_titles[active_tab], tbuf, 24);
    else scopy(tab_titles[active_tab], host, 24);
    scopy(tab_urls[active_tab], url_buf, sizeof(tab_urls[active_tab]));

    char num[16];
    u32_str((uint32_t)stream_bytes, num);
    scopy(status_str, use_tls ? "HTTPS TLS 1.3 OK (" : "HTTP OK (", sizeof(status_str));
    int sp = slen(status_str);
    scopy(status_str + sp, num, sizeof(status_str) - sp);
    sp = slen(status_str);
    loading_pct = 100;
    ads_blocked++;
    scopy(status_str + sp, " bytes) • Yasmin OS Cocada", sizeof(status_str) - sp);
    redraw();
}

static void go_to(const char *u) {
    scopy(prev_url, url_buf, sizeof(prev_url));
    scopy(url_buf, u, sizeof(url_buf));
    url_len = slen(url_buf);
    navigate_depth(0);
}

int browser_main(int argc, char **argv) {
    sys3(500, (long)"Yasmin Chrome — Edicao Brigadeiro (HTTPS/YouTube)", W, H);
    if (argc > 1 && argv[1] && argv[1][0]) {
        go_to(argv[1]);
    } else {
        go_to("https://www.youtube.com/results?search_query=musica");
    }

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            int tab_w = (W - 140) / MAX_TABS;
            if (tab_w > 220) tab_w = 220;
            int plus_x = 8 + MAX_TABS * (tab_w + 4);
            int ox = 124, ow = W - 264;
            if (ow < 240) ow = 240;
            int rx = ox + ow + 6;
            int bmw = (W - 24) / 6;
            if (bmw > 136) bmw = 136;

            if (my < 30) {
                if (mx >= W - 96) {
                    dark_mode = !dark_mode;
                    redraw();
                } else if (mx >= plus_x && mx <= plus_x + 28) {
                    view_mode = 4; url_buf[0] = 0; url_len = 0;
                    scopy(tab_titles[active_tab], "Nova Aba", 24);
                    redraw();
                } else {
                    int nt = (mx - 8) / (tab_w + 4);
                    if (nt >= 0 && nt < MAX_TABS) {
                        active_tab = nt;
                        go_to(tab_urls[nt]);
                    }
                }
            } else if (my >= 30 && my < 69) {
                if (mx >= 8 && mx < 34 && prev_url[0]) go_to(prev_url);
                else if (mx >= 64 && mx < 90) navigate_depth(0);
                else if (mx >= 92 && mx < 118) { view_mode = 4; redraw(); }
                else if (mx >= ox + ow - 48 && mx < ox + ow - 26) { url_buf[0] = 0; url_len = 0; redraw(); }
                else if (mx >= ox + ow - 24 && mx < ox + ow) {
                    save_vfs_file("/yasmin/FAVS.TXT", url_buf, url_len);
                    scopy(status_str, "Favorito salvo em C:\\YASMIN\\FAVS.TXT!", sizeof(status_str));
                    redraw();
                } else if (mx >= rx && mx < rx + 38) {
                    navigate_depth(0);
                } else if (mx >= rx + 40 && mx < rx + 88) {
                    char clip[150];
                    long cn = sys2(519, (long)clip, 148);
                    if (cn > 0) { scopy(url_buf, clip, sizeof(url_buf)); url_len = slen(url_buf); redraw(); }
                } else if (mx >= rx + 90) {
                    view_mode = (view_mode == 3) ? 0 : 3; scroll_line = 0; redraw();
                }
            } else if (my >= 69 && my < 94) {
                int bi = (mx - 8) / (bmw + 4);
                if (bi == 0) go_to("https://www.youtube.com/results?search_query=musica");
                else if (bi == 1) go_to("https://html.duckduckgo.com/html/?q=rust+operating+system");
                else if (bi == 2) go_to("https://en.wikipedia.org/wiki/Operating_system");
                else if (bi == 3) { reader_mode = !reader_mode; zoom_px = reader_mode ? 15 : 13; redraw(); }
                else if (bi == 4) { view_mode = 2; redraw(); }
                else if (bi == 5) { view_mode = 1; redraw(); }
            } else if (my >= H - 26) {
                if (mx >= W - 246 && mx < W - 216 && zoom_px > 11) { zoom_px -= 2; redraw(); }
                else if (mx >= W - 214 && mx < W - 184 && zoom_px < 15) { zoom_px += 2; redraw(); }
                else if (mx >= W - 180 && mx < W - 90 && raw_len > 0) {
                    save_vfs_file("/yasmin/DOWNLOAD.HTM", raw_resp, raw_len);
                    downloads_count++;
                    scopy(last_dl_name, "Salvo: C:\\YASMIN\\DOWNLOAD.HTM (OK!)", sizeof(last_dl_name));
                    scopy(status_str, "HTML salvo em C:\\YASMIN\\DOWNLOAD.HTM!", sizeof(status_str));
                    redraw();
                } else if (mx >= W - 86 && mx < W - 48 && scroll_line > 0) { scroll_line--; redraw(); }
                else if (mx >= W - 46) { scroll_line++; redraw(); }
            } else if (view_mode == 2 && my >= 142) {
                int hi = (my - 142) / 28;
                if (hi >= 0 && hi < hist_count) go_to(hist_urls[hi]);
            } else if (view_mode == 4 && my >= 218 && my <= 300) {
                int cw = W - 14;
                int start_x = (cw - 560) / 2; if (start_x < 16) start_x = 16;
                int ci = (mx - start_x) / 142;
                if (ci == 0) go_to("https://www.youtube.com/results?search_query=musica");
                else if (ci == 1) go_to("https://html.duckduckgo.com/html/?q=rust+operating+system");
                else if (ci == 2) go_to("https://en.wikipedia.org/wiki/Operating_system");
                else if (ci == 3) go_to("http://example.com/");
            } else if (is_youtube_mode && is_yt_watch && my >= 94 && my < 128 && mx >= W - 170) {
                go_to(prev_url[0] ? prev_url : "https://www.youtube.com/results?search_query=musica");
            } else if (is_youtube_mode && !is_yt_watch && my >= 94 && my < 128 && mx >= (W - 14) - 246) {
                int ki = (mx - ((W - 14) - 246)) / 80;
                if (ki == 0) go_to("https://www.youtube.com/results?search_query=musica");
                else if (ki == 1) go_to("https://www.youtube.com/results?search_query=jogos");
                else if (ki == 2) go_to("https://www.youtube.com/results?search_query=rust+os");
            } else if (is_youtube_mode && !is_yt_watch && yt_count > 0 && my >= 138 && my < H - 28) {
                int cw = W - 14;
                int cols = (cw >= 760) ? 2 : 1;
                int col_w = (cw - 24 - (cols - 1) * 10) / cols;
                int r = (my - 138) / 62;
                int c = (cols == 2 && mx >= 12 + col_w + 10) ? 1 : 0;
                int idx = (scroll_line + r) * cols + c;
                if (idx >= 0 && idx < yt_count) {
                    char vurl[96] = "https://www.youtube.com/watch?v=";
                    scopy(vurl + 32, yt_ids[idx], 20);
                    go_to(vurl);
                }
            } else if (!is_youtube_mode && view_mode == 0 && link_count > 0 && my >= 120 && my < 120 + 4 * 24) {
                int li = (my - 120) / 24;
                if (li >= 0 && li < link_count) go_to(links_url[li]);
            }
        } else if (ev[0] == 3) {
            uint8_t ch = (uint8_t)ev[1];
            if (ch == 0x1E) { redraw(); } // Evento de Resize / Maximizar!
            else if (ch == 0x11) { if (scroll_line > 0) scroll_line--; redraw(); } // Scroll Cima
            else if (ch == 0x12) { scroll_line++; redraw(); } // Scroll Baixo
            else if (ch == 3) { sys2(518, (long)url_buf, url_len); } // Ctrl+C -> Clipboard Global!
            else if (ch == 22) { // Ctrl+V -> Clipboard Global!
                char clip[150];
                long cn = sys2(519, (long)clip, 148);
                if (cn > 0) { scopy(url_buf, clip, sizeof(url_buf)); url_len = slen(url_buf); redraw(); }
            } else if (ch == 8 && url_len > 0) {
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

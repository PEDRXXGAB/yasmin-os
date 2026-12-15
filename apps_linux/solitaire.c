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
#define H 336

static int deck[52];
static int deck_pos = 28;
static int waste_card = -1;
static int found[4] = { 0, 0, 0, 0 }; // topo 0..13 de cada naipe
static int col_len[7];
static int col_cards[7][16];
static int score = 0;
static uint32_t rng = 0x7A219B3D;

static void fill_rect(int x, int y, int w, int h, uint32_t c) {
    sys5(501, x, y, w, h, c);
}
static void draw_text(int x, int y, const char *s, uint32_t c) {
    sys5(502, x, y, (long)s, 11, c);
}

static uint32_t next_rand(void) {
    rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; return rng;
}

static void deal(void) {
    for (int i = 0; i < 52; i++) deck[i] = i;
    for (int i = 51; i > 0; i--) {
        int j = (int)(next_rand() % (uint32_t)(i + 1));
        int t = deck[i]; deck[i] = deck[j]; deck[j] = t;
    }
    int k = 0;
    for (int c = 0; c < 7; c++) {
        col_len[c] = c + 1;
        for (int r = 0; r <= c; r++) col_cards[c][r] = deck[k++];
    }
    deck_pos = k;
    waste_card = -1;
    for (int f = 0; f < 4; f++) found[f] = 0;
    score = 0;
}

static void draw_card(int x, int y, int card, int face_up) {
    fill_rect(x, y, 52, 68, 0x164226);
    if (!face_up) {
        fill_rect(x + 1, y + 1, 50, 66, 0x2662B8);
        fill_rect(x + 4, y + 4, 44, 60, 0x3A82DC);
        draw_text(x + 16, y + 26, "Y*", 0xD8F0FF);
        return;
    }
    fill_rect(x + 1, y + 1, 50, 66, 0xFFFFFF);
    int suit = card / 13; // 0=Copas,1=Ouros,2=Espadas,3=Paus
    int rank = (card % 13) + 1;
    uint32_t col = (suit < 2) ? 0xD0242A : 0x18222C;
    const char *suits[4] = { "H", "D", "S", "C" };
    char lbl[4];
    if (rank == 1) { lbl[0] = 'A'; lbl[1] = 0; }
    else if (rank == 10) { lbl[0] = '1'; lbl[1] = '0'; lbl[2] = 0; }
    else if (rank == 11) { lbl[0] = 'J'; lbl[1] = 0; }
    else if (rank == 12) { lbl[0] = 'Q'; lbl[1] = 0; }
    else if (rank == 13) { lbl[0] = 'K'; lbl[1] = 0; }
    else { lbl[0] = (char)('0' + rank); lbl[1] = 0; }
    draw_text(x + 6, y + 6, lbl, col);
    draw_text(x + 34, y + 6, suits[suit], col);
    draw_text(x + 20, y + 32, suits[suit], col);
}

static void render(void) {
    // Mesa verde veludo estilo Windows Vista Solitaire
    fill_rect(0, 0, W, H, 0x1A6B38);
    fill_rect(0, 0, W, 32, 0x124C28);
    draw_text(12, 10, "Paciencia Vista (Solitaire)", 0xE8FFF0);
    fill_rect(W - 98, 5, 86, 22, 0x2C88C8);
    draw_text(W - 88, 10, "Novo Jogo", 0xFFFFFF);

    // Baralho (esquerda) + Descarte
    if (deck_pos < 52) draw_card(16, 44, 0, 0);
    else { fill_rect(16, 44, 52, 68, 0x14522A); draw_text(28, 70, "FIM", 0x9AD8AE); }

    if (waste_card >= 0) draw_card(78, 44, waste_card, 1);
    else fill_rect(78, 44, 52, 68, 0x14522A);

    // 4 Fundacoes (Ases -> Reis)
    const char *fsuit[4] = { "H", "D", "S", "C" };
    for (int f = 0; f < 4; f++) {
        int fx = 204 + f * 60;
        if (found[f] > 0) draw_card(fx, 44, f * 13 + (found[f] - 1), 1);
        else {
            fill_rect(fx, 44, 52, 68, 0x14522A);
            draw_text(fx + 20, 70, fsuit[f], 0x86C89E);
        }
    }

    // 7 Colunas da mesa
    for (int c = 0; c < 7; c++) {
        int cx = 16 + c * 62;
        if (col_len[c] == 0) {
            fill_rect(cx, 128, 52, 68, 0x14522A);
        } else {
            for (int r = 0; r < col_len[c]; r++) {
                int cy = 128 + r * 18;
                draw_card(cx, cy, col_cards[c][r], r == col_len[c] - 1);
            }
        }
    }

    fill_rect(0, H - 22, W, 22, 0x104424);
    draw_text(12, H - 16, "Clique no baralho para comprar ou na carta da coluna para subir!", 0xC8F4D6);
    sys1(503, 0);
}

static int try_send_foundation(int card) {
    int suit = card / 13;
    int rank = (card % 13) + 1;
    if (found[suit] + 1 == rank) {
        found[suit]++;
        score += 10;
        sys2(514, 780, 30);
        return 1;
    }
    return 0;
}

void _start(void) {
    sys3(500, (long)"Paciencia Vista (Solitaire)", W, H);
    deal();
    render();

    uint32_t ev[3];
    for (;;) {
        long ty = sys1(504, (long)ev);
        if (ty <= 0) break;
        if (ty == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 32 && mx >= W - 98) {
                deal();
            } else if (my >= 44 && my <= 112 && mx >= 16 && mx <= 68) {
                if (deck_pos < 52) waste_card = deck[deck_pos++];
                else { deck_pos = 28; waste_card = -1; }
                sys2(514, 460, 15);
            } else if (my >= 44 && my <= 112 && mx >= 78 && mx <= 130 && waste_card >= 0) {
                if (try_send_foundation(waste_card)) waste_card = -1;
            } else if (my >= 128) {
                int c = (mx - 16) / 62;
                if (c >= 0 && c < 7 && col_len[c] > 0) {
                    int top = col_cards[c][col_len[c] - 1];
                    if (try_send_foundation(top)) {
                        col_len[c]--;
                    }
                }
            }
            render();
        }
    }
    sys1(60, 0);
}

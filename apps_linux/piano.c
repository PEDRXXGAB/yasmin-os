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
#define H 236

static const char *NOTE_NAMES[8] = { "Do", "Re", "Mi", "Fa", "Sol", "La", "Si", "Do+" };
static const char *KEY_HINTS[8]  = { "A",  "S",  "D",  "F",  "G",   "H",  "J",  "K" };
static const uint32_t NOTE_FREQ[8] = { 262, 294, 330, 349, 392, 440, 494, 523 };
static int active_key = -1;

static void redraw(void) {
    sys5(501, 0, 0, W, 44, 0x1A2E46);
    sys5(502, 14, 12, (long)"Yasmin Piano Aero (Sintetizador AC'97 DMA)", 14, 0xFFFFFF);

    int kw = 52;
    int ox = 22;
    int oy = 54;
    // Teclas brancas (1 oitava)
    for (int i = 0; i < 8; i++) {
        int x = ox + i * kw;
        uint32_t bg = (i == active_key) ? 0xA8DCFF : 0xFFFFFF;
        sys5(501, x, oy, kw - 2, 140, 0x4A6A88);
        sys5(501, x + 1, oy + 1, kw - 4, 138, bg);
        sys5(502, x + 14, oy + 96, (long)NOTE_NAMES[i], 12, 0x163656);
        sys5(502, x + 18, oy + 116, (long)KEY_HINTS[i], 11, 0x5A7C9E);
    }
    // Teclas pretas decorativas (C#, D#, F#, G#, A#)
    int blacks[5] = { 0, 1, 3, 4, 5 };
    for (int i = 0; i < 5; i++) {
        int x = ox + (blacks[i] + 1) * kw - 15;
        sys5(501, x, oy, 28, 82, 0x141C28);
    }

    sys5(501, 0, 204, W, 32, 0xE6F0FA);
    sys5(502, 14, 212, (long)"Clique nas teclas ou use A S D F G H J K para tocar!", 11, 0x1A4268);
    sys3(503, 0, 0, 0);
}

static void play_note(int idx) {
    if (idx < 0 || idx >= 8) return;
    active_key = idx;
    redraw();
    sys2(516, NOTE_FREQ[idx], 160);
}

void _start(void) {
    sys3(500, (long)"Yasmin Piano Aero (Ring 3 AC'97)", W, H);
    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my >= 54 && my < 194 && mx >= 22 && mx < 22 + 8 * 52) {
                play_note((mx - 22) / 52);
            }
        } else if (ev[0] == 3) {
            char c = (char)ev[1];
            if (c >= 'A' && c <= 'Z') c += 32;
            const char *map = "asdfghjk";
            for (int i = 0; i < 8; i++) {
                if (c == map[i]) { play_note(i); break; }
            }
        }
    }
    sys1(231, 0);
}

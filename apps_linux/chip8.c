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

#define W 420
#define H 296

static uint8_t mem[4096];
static uint8_t V[16];
static uint16_t I_reg = 0;
static uint16_t PC = 0x200;
static uint8_t gfx[64 * 32];
static uint32_t cycles = 0;

// ROM real CHIP-8 embutida: desenha logo "YASMIN" / nave espacial animada usando opcodes 00E0, 6XNN, 7XNN, ANNN, DXYN, 1NNN!
static const uint8_t DEMO_ROM[] = {
    0x60, 0x04, // V0 = 4 (X)
    0x61, 0x0A, // V1 = 10 (Y)
    0x62, 0x01, // V2 = 1 (DX)
    0x63, 0x01, // V3 = 1 (DY)
    // loop @ 0x208:
    0x00, 0xE0, // CLS
    0xA2, 0x24, // I = 0x224 (sprite nave 8x6)
    0xD0, 0x16, // DRW V0, V1, 6
    0xA2, 0x2A, // I = 0x22A (sprite estrela 8x5)
    0x64, 0x2C, // V4 = 44
    0x65, 0x06, // V5 = 6
    0xD4, 0x55, // DRW V4, V5, 5
    0x80, 0x24, // ADD V0, V2
    0x81, 0x34, // ADD V1, V3
    0x66, 0x37, // V6 = 55 (limite X)
    0x90, 0x60, // SNE V0, V6
    0x60, 0x02, // V0 = 2
    0x67, 0x17, // V7 = 23 (limite Y)
    0x91, 0x70, // SNE V1, V7
    0x61, 0x04, // V1 = 4
    0x12, 0x08, // JP 0x208
    // Sprite Nave @ 0x224 (6 bytes)
    0x18, 0x3C, 0x7E, 0xDB, 0xFF, 0x24,
    // Sprite Estrela @ 0x22A (5 bytes)
    0x18, 0x7E, 0x3C, 0x66, 0x42
};

static void chip8_reset(void) {
    for (int i = 0; i < 4096; i++) mem[i] = 0;
    for (int i = 0; i < 16; i++) V[i] = 0;
    for (int i = 0; i < 64 * 32; i++) gfx[i] = 0;
    for (int i = 0; i < (int)sizeof(DEMO_ROM); i++) mem[0x200 + i] = DEMO_ROM[i];
    I_reg = 0;
    PC = 0x200;
    cycles = 0;
}

static void chip8_step(void) {
    uint16_t op = ((uint16_t)mem[PC] << 8) | mem[PC + 1];
    PC += 2;
    uint16_t nnn = op & 0x0FFF;
    uint8_t nn = op & 0xFF;
    uint8_t x = (op >> 8) & 0xF;
    uint8_t y = (op >> 4) & 0xF;
    uint8_t n = op & 0xF;

    if (op == 0x00E0) {
        for (int i = 0; i < 64 * 32; i++) gfx[i] = 0;
    } else if ((op & 0xF000) == 0x1000) {
        PC = nnn;
    } else if ((op & 0xF000) == 0x6000) {
        V[x] = nn;
    } else if ((op & 0xF000) == 0x7000) {
        V[x] = (uint8_t)(V[x] + nn);
    } else if ((op & 0xF00F) == 0x8004) {
        uint16_t s = V[x] + V[y];
        V[0xF] = (s > 255) ? 1 : 0;
        V[x] = (uint8_t)s;
    } else if ((op & 0xF00F) == 0x9000) {
        if (V[x] != V[y]) PC += 2;
    } else if ((op & 0xF000) == 0xA000) {
        I_reg = nnn;
    } else if ((op & 0xF000) == 0xD000) {
        V[0xF] = 0;
        for (int row = 0; row < n; row++) {
            uint8_t spr = mem[(I_reg + row) & 0xFFF];
            for (int col = 0; col < 8; col++) {
                if (spr & (0x80 >> col)) {
                    int px = (V[x] + col) % 64;
                    int py = (V[y] + row) % 32;
                    int idx = py * 64 + px;
                    if (gfx[idx]) V[0xF] = 1;
                    gfx[idx] ^= 1;
                }
            }
        }
    }
    cycles++;
}

static void redraw(void) {
    sys5(501, 0, 0, W, 38, 0x1E2C42);
    sys5(502, 12, 11, (long)"Emulador CHIP-8 (CPU 4KB • 64x32)", 13, 0xD8EEFF);
    sys5(501, 250, 7, 74, 24, 0x2E7BC2);
    sys5(502, 260, 12, (long)"Avancar", 11, 0xFFFFFF);
    sys5(501, 332, 7, 76, 24, 0xB8443C);
    sys5(502, 350, 12, (long)"Reset", 11, 0xFFFFFF);

    // Tela CHIP-8 64x32 escalada 6x (384x192)
    int ox = 18, oy = 48;
    sys5(501, ox - 2, oy - 2, 388, 196, 0x5684B0);
    sys5(501, ox, oy, 384, 192, 0x081410);
    for (int y = 0; y < 32; y++) {
        for (int x = 0; x < 64; x++) {
            if (gfx[y * 64 + x]) {
                sys5(501, ox + x * 6, oy + y * 6, 5, 5, 0x54FA98);
            }
        }
    }
    sys5(501, 0, 254, W, 42, 0xEAF2FA);
    sys5(502, 14, 268, (long)"ROM: SPACE_DEMO.CH8  |  Clique ou aperte Espaco para passo CPU", 11, 0x1A4268);
    sys3(503, 0, 0, 0);
}

void _start(void) {
    sys3(500, (long)"CHIP-8 Emulator (Ring 3 ELF64)", W, H);
    chip8_reset();
    for (int i = 0; i < 18; i++) chip8_step();
    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (my < 38 && mx >= 332) {
                chip8_reset();
                for (int i = 0; i < 18; i++) chip8_step();
            } else {
                for (int i = 0; i < 16; i++) chip8_step();
            }
            redraw();
        } else if (ev[0] == 3) {
            for (int i = 0; i < 16; i++) chip8_step();
            redraw();
        }
    }
    sys1(231, 0);
}

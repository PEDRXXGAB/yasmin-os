#include <stdint.h>

__asm__(
    ".global _start\n"
    "_start:\n"
    "    andq $-16, %rsp\n"
    "    call installer_main\n"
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

static inline long sys5(long n, long a1, long a2, long a3, long a4, long a5) {
    long r;
    register long r10 __asm__("r10") = a4;
    register long r8 __asm__("r8") = a5;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a1), "S"(a2), "d"(a3), "r"(r10), "r"(r8) : "rcx", "r11", "memory");
    return r;
}

#define W 480
#define H 330

static char log_buf[2048] = "Clique em [Instalar Yasmin OS] para gravar:\n- Bootloader UEFI Limine (BOOTX64.EFI) na particao EFI\n- Kernel Yasmin OS (YASMIN.ELF) + limine.conf\n- Estrutura de sistema em C:\\ (WINDOWS, LINUX, ETC)";
static int progress_pct = 0;
static int installed = 0;

static void redraw(void) {
    // Banner estilo Windows Vista Setup
    sys5(501, 0, 0, W, H, 0xEDF4FA);
    sys5(501, 0, 0, W, 54, 0x16546E);
    sys5(502, 16, 12, (long)"Instalacao do Yasmin OS v1.5", 18, 0xFFFFFF);
    sys5(502, 16, 35, (long)"Boot UEFI Limine + GPT + C:\\ Persistente", 12, 0xC6F2E8);

    // Caixa branca com log
    sys5(501, 14, 66, W - 28, 174, 0xAEC6DC);
    sys5(501, 15, 67, W - 30, 172, 0xFFFFFF);

    int y = 76;
    int start = 0;
    char line[74];
    for (int i = 0; ; i++) {
        char c = log_buf[i];
        if (c == 0 || c == '\n' || (i - start) >= 62) {
            int len = i - start;
            for (int k = 0; k < len && k < 70; k++) line[k] = log_buf[start + k];
            line[len] = 0;
            if (len > 0 && y < 228) {
                uint32_t col = (line[0] == '[' && line[1] == 'O') ? 0x1B7A3E : 0x183048;
                sys5(502, 24, y, (long)line, 12, col);
            }
            y += 18;
            start = (c == '\n') ? (i + 1) : i;
            if (c == 0 || y >= 228) break;
        }
    }

    // Barra de progresso estilo Vista verde
    sys5(501, 14, 250, W - 28, 18, 0x90AEC6);
    sys5(501, 15, 251, W - 30, 16, 0xE2ECF4);
    int fill = ((W - 30) * progress_pct) / 100;
    if (fill > 0) {
        sys5(501, 15, 251, fill, 16, 0x26A844);
    }

    // Botao [ Instalar no SSD/HD ]
    sys5(501, W - 188, 280, 174, 34, installed ? 0x268A40 : 0x2C6FA8);
    sys5(501, W - 187, 281, 172, 32, installed ? 0xE6F8EA : 0xDCEEFF);
    sys5(502, W - 170, 290, (long)(installed ? "Instalado com Sucesso!" : "Instalar Yasmin OS"), 13, installed ? 0x14642A : 0x12385E);

    sys3(503, 0, 0, 0);
}

int installer_main(void) {
    sys3(500, (long)"Instalador do Yasmin OS (UEFI GPT)", W, H);
    redraw();

    uint32_t ev[3];
    while (sys1(504, (long)ev) > 0) {
        if (ev[0] == 1 && !installed) {
            int mx = (int)ev[1], my = (int)ev[2];
            if (mx >= W - 188 && mx <= W - 14 && my >= 280 && my <= 314) {
                progress_pct = 35;
                redraw();
                long rc = sys2(520, (long)log_buf, sizeof(log_buf));
                progress_pct = (rc == 0) ? 100 : 0;
                installed = (rc == 0);
                redraw();
            }
        }
    }
    sys1(231, 0);
    return 0;
}

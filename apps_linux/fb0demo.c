#include <fcntl.h>
#include <linux/fb.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

static uint32_t framebuf[320 * 200];

int main(void) {
    // 1. Teste real de mmap() de arquivo Linux (/proc/cpuinfo)!
    int fd_cpu = open("/proc/cpuinfo", O_RDONLY);
    if (fd_cpu >= 0) {
        char *mapped = (char *)mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd_cpu, 0);
        if (mapped != MAP_FAILED) {
            printf("[FB0DEMO glibc] mmap(/proc/cpuinfo) OK! Primeiros bytes: %.42s\n", mapped);
            munmap(mapped, 4096);
        }
        close(fd_cpu);
    }

    // 2. Abre /dev/fb0 padrao Linux e consulta resolucao via ioctl(FBIOGET_VSCREENINFO)!
    int fb = open("/dev/fb0", O_RDWR);
    if (fb < 0) {
        printf("[FB0DEMO] Erro ao abrir /dev/fb0\n");
        return 1;
    }
    struct fb_var_screeninfo vinfo;
    int w = 320, h = 200;
    if (ioctl(fb, FBIOGET_VSCREENINFO, &vinfo) == 0 && vinfo.xres > 0 && vinfo.yres > 0) {
        w = (int)vinfo.xres;
        h = (int)vinfo.yres;
        printf("[FB0DEMO glibc] /dev/fb0 detectado via ioctl: %dx%d @ %dbpp\n", w, h, vinfo.bits_per_pixel);
    }
    fflush(stdout);

    // 3. Renderiza animacao Plasma Aero 32-bit escrevendo direto em /dev/fb0!
    for (int f = 0; f < 180; f++) {
        for (int y = 0; y < h; y++) {
            int row = y * w;
            for (int x = 0; x < w; x++) {
                int v1 = (x + f * 3) ^ (y + f * 2);
                int v2 = ((x * 2 - w) * (x * 2 - w) + (y * 2 - h) * (y * 2 - h)) >> 7;
                uint8_t r = (uint8_t)((v1 + v2 + f * 4) & 0xFF);
                uint8_t g = (uint8_t)(((x + y + f * 2) >> 1) & 0xFF);
                uint8_t b = (uint8_t)(160 + ((v1 ^ v2) & 0x5F));
                // Barra superior estilizada
                if (y < 22) { r = 24; g = 62; b = 124; }
                framebuf[row + x] = ((uint32_t)r << 16) | ((uint32_t)g << 8) | (uint32_t)b;
            }
        }
        lseek(fb, 0, SEEK_SET);
        ssize_t nw = write(fb, framebuf, (size_t)(w * h * 4));
        (void)nw;
        usleep(45000);
    }
    close(fb);
    return 0;
}

#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/mman.h>
#include <sys/syscall.h>

static int my_memfd_create(const char *name, unsigned int flags) {
    return (int)syscall(319, name, flags);
}

static void wl_send(int fd, uint32_t obj, uint16_t op, const uint32_t *args, int nargs, int pass_fd) {
    uint32_t buf[32];
    uint32_t size = (uint32_t)(8 + nargs * 4);
    buf[0] = obj;
    buf[1] = (size << 16) | op;
    for (int i = 0; i < nargs; i++) buf[2 + i] = args[i];

    struct iovec iov = { .iov_base = buf, .iov_len = size };
    struct msghdr msg;
    memset(&msg, 0, sizeof(msg));
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;

    char cbuf[CMSG_SPACE(sizeof(int))];
    if (pass_fd >= 0) {
        memset(cbuf, 0, sizeof(cbuf));
        msg.msg_control = cbuf;
        msg.msg_controllen = sizeof(cbuf);
        struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
        cmsg->cmsg_level = SOL_SOCKET;
        cmsg->cmsg_type = SCM_RIGHTS;
        cmsg->cmsg_len = CMSG_LEN(sizeof(int));
        memcpy(CMSG_DATA(cmsg), &pass_fd, sizeof(int));
    }
    sendmsg(fd, &msg, 0);
}

static void wl_send_str_arg(int fd, uint32_t obj, uint16_t op, const char *s) {
    uint32_t buf[32];
    memset(buf, 0, sizeof(buf));
    uint32_t slen = (uint32_t)strlen(s) + 1;
    uint32_t padded = (slen + 3) & ~3u;
    uint32_t size = 8 + 4 + padded;
    buf[0] = obj;
    buf[1] = (size << 16) | op;
    buf[2] = slen;
    memcpy(&buf[3], s, slen);
    if (write(fd, buf, size) < 0) return;
}

static void wl_registry_bind(int fd, uint32_t reg_id, uint32_t name, const char *iface, uint32_t ver, uint32_t new_id) {
    uint32_t buf[32];
    memset(buf, 0, sizeof(buf));
    uint32_t slen = (uint32_t)strlen(iface) + 1;
    uint32_t padded = (slen + 3) & ~3u;
    uint32_t words = padded / 4;
    uint32_t size = 8 + 4 + 4 + padded + 8;
    buf[0] = reg_id;
    buf[1] = (size << 16) | 0; // bind = opcode 0
    buf[2] = name;
    buf[3] = slen;
    memcpy(&buf[4], iface, slen);
    buf[4 + words] = ver;
    buf[5 + words] = new_id;
    if (write(fd, buf, size) < 0) return;
}

static void fill_px(uint32_t *fb, int w, int h, int x, int y, int rw, int rh, uint32_t c) {
    for (int j = y; j < y + rh && j < h; j++) {
        if (j < 0) continue;
        for (int i = x; i < x + rw && i < w; i++) {
            if (i < 0) continue;
            fb[j * w + i] = c;
        }
    }
}

int main(void) {
    int sock = socket(AF_UNIX, SOCK_STREAM, 0);
    if (sock < 0) {
        printf("[Wayland] Falha ao criar socket AF_UNIX\n");
        return 1;
    }

    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    strcpy(addr.sun_path, "/run/user/0/wayland-0");
    if (connect(sock, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        printf("[Wayland] Falha ao conectar em /run/user/0/wayland-0\n");
        return 1;
    }

    // 1. wl_display::get_registry(new_id=2)
    uint32_t a1[1] = { 2 };
    wl_send(sock, 1, 1, a1, 1, -1);

    // Le eventos wl_registry::global do compositor Aero!
    uint8_t evbuf[512];
    ssize_t rn = recv(sock, evbuf, sizeof(evbuf), 0);
    printf("[Wayland] Conectado a /run/user/0/wayland-0! Recebidos %ld bytes de globais.\n", (long)rn);

    // 2. Bind nos globais: wl_compositor(3), wl_shm(4), xdg_wm_base(5)
    wl_registry_bind(sock, 2, 1, "wl_compositor", 4, 3);
    wl_registry_bind(sock, 2, 2, "wl_shm", 1, 4);
    wl_registry_bind(sock, 2, 3, "xdg_wm_base", 2, 5);

    // 3. Criar wl_surface(6), xdg_surface(7), xdg_toplevel(8) + set_title
    uint32_t cs[1] = { 6 };
    wl_send(sock, 3, 0, cs, 1, -1);
    uint32_t xgs[2] = { 7, 6 };
    wl_send(sock, 5, 2, xgs, 2, -1);
    uint32_t xgt[1] = { 8 };
    wl_send(sock, 7, 1, xgt, 1, -1);
    wl_send_str_arg(sock, 8, 2, "Wayland Native Client (wayland-0 / wl_shm)");

    // 4. Criar memfd_create + ftruncate + mmap(MAP_SHARED) para wl_shm (480x320 XRGB8888)
    const int W = 480, H = 320, STRIDE = W * 4, SIZE = STRIDE * H;
    int mfd = my_memfd_create("wl_shm_buf", 0);
    if (mfd < 0 || ftruncate(mfd, SIZE) < 0) {
        printf("[Wayland] Falha no memfd/ftruncate\n");
        return 1;
    }
    uint32_t *px = (uint32_t *)mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
    if (px == MAP_FAILED) {
        printf("[Wayland] Falha no mmap(memfd)\n");
        return 1;
    }

    // 5. wl_shm::create_pool(new_id=9, size) passando mfd via SCM_RIGHTS!
    uint32_t pool_args[2] = { 9, (uint32_t)SIZE };
    wl_send(sock, 4, 0, pool_args, 2, mfd);

    // 6. wl_shm_pool::create_buffer(new_id=10, offset=0, W, H, STRIDE, XRGB8888=1)
    uint32_t buf_args[6] = { 10, 0, (uint32_t)W, (uint32_t)H, (uint32_t)STRIDE, 1 };
    wl_send(sock, 9, 0, buf_args, 6, -1);

    // Desenha UI moderna Firefox/Wayland direto no buffer XRGB8888 compartilhado!
    for (int y = 0; y < H; y++) {
        uint8_t r = (uint8_t)(24 + (y * 32) / H);
        uint8_t g = (uint8_t)(22 + (y * 18) / H);
        uint8_t b = (uint8_t)(54 + (y * 64) / H);
        uint32_t col = ((uint32_t)r << 16) | ((uint32_t)g << 8) | b;
        for (int x = 0; x < W; x++) px[y * W + x] = col;
    }
    // Barra superior estilo Firefox Proton Dark
    fill_px(px, W, H, 0, 0, W, 38, 0x1C1B22);
    fill_px(px, W, H, 12, 8, 150, 26, 0x42414D); // Aba ativa Firefox
    fill_px(px, W, H, 18, 15, 12, 12, 0xFF7139); // Icone raposa laranja
    fill_px(px, W, H, 170, 12, 110, 20, 0x2B2A33); // Segunda aba
    // Barra de URL
    fill_px(px, W, H, 0, 38, W, 36, 0x2B2A33);
    fill_px(px, W, H, 56, 44, W - 76, 24, 0x1C1B22);
    fill_px(px, W, H, 64, 51, 10, 10, 0x3FE1B0); // Cadeado HTTPS verde

    // Logo estilizado Firefox/Wayland (circulo laranja + roxo no centro)
    int cx = W / 2, cy = 186;
    for (int y = cy - 64; y <= cy + 64; y++) {
        for (int x = cx - 64; x <= cx + 64; x++) {
            int dx = x - cx, dy = y - cy;
            int d2 = dx * dx + dy * dy;
            if (d2 < 3600 && d2 > 900) {
                uint32_t c = (dx + dy > 0) ? 0xFF7139 : ((dy < 0) ? 0xFFBD4F : 0x9059FF);
                px[y * W + x] = c;
            } else if (d2 <= 900) {
                px[y * W + x] = 0x3A2C7A;
            }
        }
    }
    // Barra inferior de status Wayland
    fill_px(px, W, H, 24, H - 44, W - 48, 28, 0x23223A);
    fill_px(px, W, H, 32, H - 36, 12, 12, 0x3FE1B0);

    // 7. wl_surface::attach(buf=10, 0, 0) + wl_surface::commit()!
    uint32_t att[3] = { 10, 0, 0 };
    wl_send(sock, 6, 1, att, 3, -1);
    wl_send(sock, 6, 6, NULL, 0, -1);

    // Mantem a janela Wayland viva por alguns segundos respondendo a eventos
    for (int i = 0; i < 600; i++) {
        usleep(50000);
    }
    close(sock);
    return 0;
}

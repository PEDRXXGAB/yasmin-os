#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/mman.h>
#include <sys/syscall.h>

// Prototipos oficiais de libglib-2.0.so.0 e libcairo.so.2
extern char *g_strdup_printf(const char *format, ...);
extern void g_free(void *mem);

typedef struct _cairo_surface cairo_surface_t;
typedef struct _cairo cairo_t;
extern cairo_surface_t *cairo_image_surface_create_for_data(unsigned char *data, int format, int width, int height, int stride);
extern cairo_t *cairo_create(cairo_surface_t *target);
extern void cairo_set_source_rgb(cairo_t *cr, double r, double g, double b);
extern void cairo_paint(cairo_t *cr);
extern void cairo_rectangle(cairo_t *cr, double x, double y, double w, double h);
extern void cairo_arc(cairo_t *cr, double xc, double yc, double radius, double a1, double a2);
extern void cairo_fill(cairo_t *cr);
extern void cairo_set_line_width(cairo_t *cr, double width);
extern void cairo_stroke(cairo_t *cr);
extern void cairo_surface_flush(cairo_surface_t *surface);
extern void cairo_destroy(cairo_t *cr);
extern void cairo_surface_destroy(cairo_surface_t *surface);

static void wl_send(int fd, uint32_t obj, uint16_t op, const uint32_t *args, int nargs, int pass_fd) {
    uint32_t buf[32];
    uint32_t size = (uint32_t)(8 + nargs * 4);
    buf[0] = obj; buf[1] = (size << 16) | op;
    for (int i = 0; i < nargs; i++) buf[2 + i] = args[i];
    struct iovec iov = { .iov_base = buf, .iov_len = size };
    struct msghdr msg; memset(&msg, 0, sizeof(msg));
    msg.msg_iov = &iov; msg.msg_iovlen = 1;
    char cbuf[CMSG_SPACE(sizeof(int))];
    if (pass_fd >= 0) {
        memset(cbuf, 0, sizeof(cbuf));
        msg.msg_control = cbuf; msg.msg_controllen = sizeof(cbuf);
        struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
        cmsg->cmsg_level = SOL_SOCKET; cmsg->cmsg_type = SCM_RIGHTS;
        cmsg->cmsg_len = CMSG_LEN(sizeof(int));
        memcpy(CMSG_DATA(cmsg), &pass_fd, sizeof(int));
    }
    sendmsg(fd, &msg, 0);
}

static void wl_bind(int fd, uint32_t reg, uint32_t name, const char *iface, uint32_t ver, uint32_t nid) {
    uint32_t buf[32]; memset(buf, 0, sizeof(buf));
    uint32_t slen = (uint32_t)strlen(iface) + 1;
    uint32_t pad = (slen + 3) & ~3u;
    uint32_t sz = 8 + 8 + pad + 8;
    buf[0] = reg; buf[1] = (sz << 16) | 0;
    buf[2] = name; buf[3] = slen;
    memcpy(&buf[4], iface, slen);
    buf[4 + pad / 4] = ver; buf[5 + pad / 4] = nid;
    if (write(fd, buf, sz) < 0) {}
}

static void wl_str(int fd, uint32_t obj, uint16_t op, const char *s) {
    uint32_t buf[32]; memset(buf, 0, sizeof(buf));
    uint32_t slen = (uint32_t)strlen(s) + 1;
    uint32_t pad = (slen + 3) & ~3u;
    uint32_t sz = 12 + pad;
    buf[0] = obj; buf[1] = (sz << 16) | op; buf[2] = slen;
    memcpy(&buf[3], s, slen);
    if (write(fd, buf, sz) < 0) {}
}

int main(void) {
    char *banner = g_strdup_printf("Cairo + GLib + Pixman OFICIAIS em Ring 3 (Wayland Aero)");
    printf("=== YASMIN OS BEIJINHO: %s ===\n", banner);

    int sock = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un addr; memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    strcpy(addr.sun_path, "/run/user/0/wayland-0");
    if (connect(sock, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        printf("[CAIRO] Erro ao conectar no Wayland\n");
        g_free(banner);
        return 1;
    }

    uint32_t a1[1] = { 2 }; wl_send(sock, 1, 1, a1, 1, -1);
    uint8_t ev[512]; (void)recv(sock, ev, sizeof(ev), 0);
    wl_bind(sock, 2, 1, "wl_compositor", 4, 3);
    wl_bind(sock, 2, 2, "wl_shm", 1, 4);
    wl_bind(sock, 2, 3, "xdg_wm_base", 3, 5);
    uint32_t cs[1] = { 6 }; wl_send(sock, 3, 0, cs, 1, -1);
    uint32_t xs[2] = { 7, 6 }; wl_send(sock, 5, 2, xs, 2, -1);
    uint32_t xt[1] = { 8 }; wl_send(sock, 7, 1, xt, 1, -1);
    wl_str(sock, 8, 2, banner);

    const int W = 440, H = 300, STRIDE = W * 4, SIZE = STRIDE * H;
    int mfd = (int)syscall(319, "cairo_wl", 0);
    if (ftruncate(mfd, SIZE) < 0) {}
    unsigned char *px = (unsigned char *)mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);

    // Renderizacao vetorial REAL com libcairo.so.2 + libpixman-1.so.0!
    cairo_surface_t *surf = cairo_image_surface_create_for_data(px, 1 /* CAIRO_FORMAT_RGB24 */, W, H, STRIDE);
    cairo_t *cr = cairo_create(surf);
    cairo_set_source_rgb(cr, 0.11, 0.10, 0.22);
    cairo_paint(cr);

    // Barra superior estilo Firefox Proton
    cairo_set_source_rgb(cr, 0.17, 0.16, 0.24);
    cairo_rectangle(cr, 0, 0, W, 42);
    cairo_fill(cr);

    // Circulos vetoriais anti-aliased Cairo (paleta Firefox + Yasmin OS!)
    cairo_set_source_rgb(cr, 1.0, 0.44, 0.22);
    cairo_arc(cr, W / 2.0, 168.0, 74.0, 0.0, 6.2831853);
    cairo_fill(cr);

    cairo_set_source_rgb(cr, 0.56, 0.35, 1.0);
    cairo_arc(cr, W / 2.0 - 16.0, 168.0, 48.0, 0.0, 6.2831853);
    cairo_fill(cr);

    cairo_set_source_rgb(cr, 1.0, 0.78, 0.28);
    cairo_set_line_width(cr, 8.0);
    cairo_arc(cr, W / 2.0, 168.0, 86.0, 0.4, 4.8);
    cairo_stroke(cr);

    cairo_surface_flush(surf);
    cairo_destroy(cr);
    cairo_surface_destroy(surf);

    uint32_t pa[2] = { 9, (uint32_t)SIZE }; wl_send(sock, 4, 0, pa, 2, mfd);
    uint32_t ba[6] = { 10, 0, W, H, STRIDE, 1 }; wl_send(sock, 9, 0, ba, 6, -1);
    uint32_t at[3] = { 10, 0, 0 }; wl_send(sock, 6, 1, at, 3, -1);
    wl_send(sock, 6, 6, NULL, 0, -1);

    printf("[CAIRO] Frame 440x300 renderizado por libcairo.so.2 + libpixman-1.so.0 e enviado via Wayland!\n");
    g_free(banner);
    for (int i = 0; i < 60; i++) usleep(50000);
    close(sock);
    return 0;
}

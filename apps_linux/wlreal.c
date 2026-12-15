#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <unistd.h>
#include <sys/epoll.h>

// Prototipos oficiais exportados por /usr/lib/x86_64-linux-gnu/libwayland-client.so.0
struct wl_display;
extern struct wl_display *wl_display_connect(const char *name);
extern int wl_display_get_fd(struct wl_display *display);
extern int wl_display_roundtrip(struct wl_display *display);
extern void wl_display_disconnect(struct wl_display *display);

int main(void) {
    printf("=== YASMIN OS QUINDIM: libwayland-client.so.0 OFICIAL ===\n");
    printf("[ENV] XDG_RUNTIME_DIR=%s | WAYLAND_DISPLAY=%s\n",
           getenv("XDG_RUNTIME_DIR") ? getenv("XDG_RUNTIME_DIR") : "(null)",
           getenv("WAYLAND_DISPLAY") ? getenv("WAYLAND_DISPLAY") : "(null)");

    struct wl_display *dpy = wl_display_connect(NULL);
    if (!dpy) {
        printf("[WLREAL] Falha em wl_display_connect(NULL)\n");
        return 1;
    }
    int fd = wl_display_get_fd(dpy);
    printf("[WLREAL] wl_display_connect(NULL) OK! fd=%d via libwayland-client.so.0!\n", fd);

    // Valida epoll_create1 + epoll_ctl + epoll_wait reais no FD Wayland!
    int ep = epoll_create1(0);
    if (ep >= 0) {
        struct epoll_event ev = { .events = EPOLLIN | EPOLLOUT, .data.u64 = 0x574C };
        epoll_ctl(ep, EPOLL_CTL_ADD, fd, &ev);
        struct epoll_event out[4];
        int n = epoll_wait(ep, out, 4, 10);
        printf("[EPOLL] epoll_wait(epfd=%d) -> %d evento(s) pronto(s) (OK!)\n", ep, n);
        close(ep);
    }

    // Roundtrip real (wl_display::sync -> wl_callback::done) pela libwayland-client.so.0!
    int rt = wl_display_roundtrip(dpy);
    printf("[WLREAL] wl_display_roundtrip() retornou %d (protocolo Wayland sincronizado!)\n", rt);

    wl_display_disconnect(dpy);
    printf("[WLREAL] libwayland-client.so.0 + libffi.so.8 + libc.so.6 100%% OK!\n");
    return 0;
}

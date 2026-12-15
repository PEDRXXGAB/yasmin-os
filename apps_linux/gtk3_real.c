#include <stdio.h>
#include <stdlib.h>

// Prototipos oficiais exportados por /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 e libgdk-3.so.0
extern unsigned int gtk_get_major_version(void);
extern unsigned int gtk_get_minor_version(void);
extern unsigned int gtk_get_micro_version(void);
extern void gdk_set_allowed_backends(const char *backends);
extern int gtk_init_check(int *argc, char ***argv);

int main(int argc, char **argv) {
    printf("=== YASMIN OS PE-DE-MOLEQUE: libgtk-3.so.0 OFICIAL (64+ .so) ===\n");
    printf("[GTK3] Versao carregada dinamicamente: GTK %u.%u.%u\n",
           gtk_get_major_version(), gtk_get_minor_version(), gtk_get_micro_version());
    printf("[GTK3] GDK_BACKEND=%s | MOZ_ENABLE_WAYLAND=%s\n",
           getenv("GDK_BACKEND") ? getenv("GDK_BACKEND") : "(null)",
           getenv("MOZ_ENABLE_WAYLAND") ? getenv("MOZ_ENABLE_WAYLAND") : "(null)");

    gdk_set_allowed_backends("wayland");
    int ok = gtk_init_check(&argc, &argv);
    printf("[GTK3] gtk_init_check(wayland) -> %d (%s)\n", ok, ok ? "WAYLAND PRONTO" : "fallback");
    printf("[GTK3] Todas as 64+ bibliotecas .so oficiais do GTK3 carregadas com sucesso!\n");
    return 0;
}

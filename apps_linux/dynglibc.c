#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    printf("=== BINARIO LINUX DINAMICO REAL (glibc libc.so.6 + ld-linux-x86-64.so.2) ===\n");
    char *buf = (char *)malloc(128);
    if (buf) {
        strcpy(buf, "malloc() + printf() executados via /lib/x86_64-linux-gnu/libc.so.6 OFICIAL!");
        printf("[DYNGLIBC] %s\n", buf);
        free(buf);
    }
    FILE *f = fopen("/etc/os-release", "r");
    if (f) {
        char line[128];
        if (fgets(line, sizeof(line), f)) {
            printf("[DYNGLIBC] /etc/os-release via fopen(): %s", line);
        }
        fclose(f);
    }
    printf("[DYNGLIBC] Sucesso total em Ring 3 com bibliotecas compartilhadas (.so) reais!\n");
    return 0;
}

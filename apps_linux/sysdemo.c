#include "../sdk/yasmin_libc.h"

YASMIN_MAIN(sysdemo_main) {
    (void)argc;
    (void)argv;
    printf("[yasmin_libc] Alocando buffer dinamico com malloc() via SYS_brk...\n");

    char *buf = (char *)malloc(256);
    if (!buf) {
        printf("ERRO: malloc falhou!\n");
        return 1;
    }

    const char *msg = "Arquivo gravado via yasmin_libc (fopen/fwrite/malloc/printf)!\n";
    memcpy(buf, msg, strlen(msg) + 1);

    YFILE *f = fopen("C:\\LIBCDEMO.TXT", "w");
    if (f) {
        fwrite(buf, 1, strlen(buf), f);
        fclose(f);
        printf("[yasmin_libc] C:\\LIBCDEMO.TXT salvo (%d bytes).\n", (long long)strlen(buf));
    }

    YFILE *r = fopen("C:\\LIBCDEMO.TXT", "r");
    if (r) {
        char out[128];
        memset(out, 0, sizeof(out));
        size_t got = fread(out, 1, 120, r);
        fclose(r);
        printf("[yasmin_libc] Lido (%d bytes): %s", (long long)got, out);
    }
    free(buf);
    return 0;
}

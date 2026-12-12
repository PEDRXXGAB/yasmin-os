#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/utsname.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        printf("Yasmin BusyBox v1.0 (glibc -static nativo Ring 3)\n");
        printf("Applets: uname, echo, cat, grep, wc, id\n");
        printf("Uso: busybox.elf <applet> [args...]\n");
        return 0;
    }
    const char *cmd = argv[1];
    if (strcmp(cmd, "uname") == 0) {
        struct utsname u;
        memset(&u, 0, sizeof(u));
        uname(&u);
        printf("%s %s %s %s\n", u.sysname, u.nodename, u.release, u.machine);
    } else if (strcmp(cmd, "echo") == 0) {
        for (int i = 2; i < argc; i++) printf("%s%s", argv[i], (i + 1 < argc) ? " " : "");
        printf("\n");
    } else if (strcmp(cmd, "id") == 0) {
        printf("uid=0(root) gid=0(root) groups=0(yasmin-admin)\n");
    } else if (strcmp(cmd, "cat") == 0 && argc >= 3) {
        FILE *f = fopen(argv[2], "r");
        if (!f) { printf("cat: erro ao abrir %s\n", argv[2]); return 1; }
        char buf[256];
        while (fgets(buf, sizeof(buf), f)) fputs(buf, stdout);
        fclose(f);
    } else if (strcmp(cmd, "grep") == 0 && argc >= 4) {
        FILE *f = fopen(argv[3], "r");
        if (!f) { printf("grep: erro ao abrir %s\n", argv[3]); return 1; }
        char buf[256];
        while (fgets(buf, sizeof(buf), f)) {
            if (strstr(buf, argv[2])) fputs(buf, stdout);
        }
        fclose(f);
    } else {
        printf("busybox: applet desconhecido '%s'\n", cmd);
    }
    return 0;
}

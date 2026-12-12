#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/utsname.h>

int main(int argc, char **argv) {
    struct utsname u;
    memset(&u, 0, sizeof(u));
    uname(&u);

    printf("=== Binario Linux REAL (glibc -static) no Yasmin OS! ===\n");
    printf("uname(): %s %s %s (%s)\n", u.sysname, u.nodename, u.release, u.machine);
    printf("argc=%d | argv[0]=%s\n", argc, argc > 0 ? argv[0] : "?");

    int *arr = (int *)malloc(16 * sizeof(int));
    if (arr) {
        int sum = 0;
        for (int i = 0; i < 16; i++) {
            arr[i] = (i + 1) * 10;
            sum += arr[i];
        }
        printf("malloc(64 bytes) OK! Soma(10..160) = %d\n", sum);
        free(arr);
    }
    return 0;
}

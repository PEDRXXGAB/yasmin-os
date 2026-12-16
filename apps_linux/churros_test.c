#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <sys/syscall.h>
#include <linux/futex.h>

int main(void) {
    printf("[CHURROS] Testando overlay gravavel /tmp + futex real + execve real...\n");

    // 1. Escrita/leitura/remocao em /tmp (overlay RAMFS gravavel)
    int fd = open("/tmp/churros.txt", O_CREAT | O_RDWR | O_TRUNC, 0644);
    if (fd < 0) {
        printf("[CHURROS] FAIL open /tmp: errno=%d\n", errno);
        return 1;
    }
    const char *msg = "YASMIN_CHURROS_OK";
    write(fd, msg, strlen(msg));
    close(fd);

    char buf[64] = {0};
    fd = open("/tmp/churros.txt", O_RDONLY);
    if (fd < 0 || read(fd, buf, sizeof(buf) - 1) <= 0 || strcmp(buf, msg) != 0) {
        printf("[CHURROS] FAIL read /tmp: got='%s'\n", buf);
        return 2;
    }
    close(fd);
    unlink("/tmp/churros.txt");
    printf("[CHURROS] [OK] Overlay /tmp gravavel verificado ('%s')\n", buf);

    // 2. Futex real: FUTEX_WAIT com valor diferente deve retornar EAGAIN
    int fut = 42;
    long r = syscall(SYS_futex, &fut, FUTEX_WAIT, 99, NULL, NULL, 0);
    if (r != -1 || errno != EAGAIN) {
        printf("[CHURROS] FAIL futex EAGAIN: r=%ld errno=%d\n", r, errno);
        return 3;
    }
    long w = syscall(SYS_futex, &fut, FUTEX_WAKE, 1, NULL, NULL, 0);
    printf("[CHURROS] [OK] Futex real verificado (EAGAIN OK, wake=%ld)\n", w);

    // 3. SYS_execve real: substitui o proprio processo (mesmo PID!) por /LINUX/LINUXRL.ELF
    printf("[CHURROS] [OK] Chamando execve('/LINUX/LINUXRL.ELF') no PID=%d...\n", getpid());
    fflush(stdout);
    char *argv[] = { "/LINUX/LINUXRL.ELF", NULL };
    char *envp[] = { NULL };
    execve("/LINUX/LINUXRL.ELF", argv, envp);
    printf("[CHURROS] FAIL execve retornou errno=%d\n", errno);
    return 4;
}

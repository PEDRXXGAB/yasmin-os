#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <arpa/inet.h>
#include <sys/socket.h>

int main(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        printf("[POSIXNET] Erro ao criar socket AF_INET\n");
        return 1;
    }
    struct sockaddr_in sa;
    memset(&sa, 0, sizeof(sa));
    sa.sin_family = AF_INET;
    sa.sin_port = htons(80);
    // example.com (93.184.215.14)
    sa.sin_addr.s_addr = inet_addr("93.184.215.14");

    printf("[POSIXNET] Conectando via socket(AF_INET) POSIX padrao Linux...\n");
    if (connect(fd, (struct sockaddr *)&sa, sizeof(sa)) == 0) {
        const char *req = "GET / HTTP/1.0\r\nHost: example.com\r\n\r\n";
        send(fd, req, strlen(req), 0);
        char buf[256];
        ssize_t n = recv(fd, buf, sizeof(buf) - 1, 0);
        if (n > 0) {
            buf[n] = 0;
            printf("[POSIXNET] HTTP OK (%ld bytes): %.72s\n", (long)n, buf);
        } else {
            printf("[POSIXNET] Conectado, aguardando resposta.\n");
        }
    } else {
        printf("[POSIXNET] connect() retornou erro (sem rota externa no sandbox)\n");
    }
    close(fd);
    return 0;
}

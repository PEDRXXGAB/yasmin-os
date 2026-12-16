// Build with gcc -static -no-pie firefox_ipc_test.c -o ffcheck.elf.
// Run inside Yasmin OS. A nonzero status identifies the failed line.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <poll.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)

int main(void) {
    int sockets[2], size = 0;
    socklen_t len = sizeof(size);
    char c;
    CHECK(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, sockets) == 0);
    CHECK(getsockopt(sockets[0], SOL_SOCKET, SO_SNDBUF, &size, &len) == 0 && size > 0);
    CHECK(read(sockets[0], &c, 1) == -1 && errno == EAGAIN);
    for (int i = 0; i < 2; ++i) {
        struct pollfd p = { .fd = sockets[1-i], .events = POLLIN };
        CHECK(poll(&p, 1, 0) == 0);
        CHECK(write(sockets[i], "X", 1) == 1);
        CHECK(poll(&p, 1, 0) == 1 && p.revents == POLLIN);
        CHECK(read(p.fd, &c, 1) == 1 && c == 'X');
    }

    int mem = memfd_create("ff", 0);
    CHECK(mem >= 0 && ftruncate(mem, 4096) == 0);
    volatile int *a = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, mem, 0);
    volatile int *b = mmap(NULL, 4096, PROT_READ, MAP_SHARED, mem, 0);
    CHECK(a != MAP_FAILED && b != MAP_FAILED && a != b);
    *a = 1234;
    CHECK(*b == 1234);

    int channel[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, channel) == 0);
    int sync_pipe[2];
    CHECK(pipe(sync_pipe) == 0);
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(channel[0]);
        close(sync_pipe[0]);
        *a = 7;
        if (write(sync_pipe[1], "K", 1) != 1) _exit(__LINE__);
        usleep(20000);
        if (write(channel[1], "R", 1) != 1) _exit(__LINE__);
        _exit(0);
    }
    close(channel[1]);
    close(sync_pipe[1]);
    CHECK(read(sync_pipe[0], &c, 1) == 1 && c == 'K');
    CHECK(*a == 7 && *b == 7);

    _Alignas(struct cmsghdr) char buf[CMSG_SPACE(sizeof(int))] = {0};
    struct iovec iov = { &c, 1 };
    struct msghdr msg = {
        .msg_iov = &iov, .msg_iovlen = 1,
        .msg_control = buf, .msg_controllen = sizeof(buf)
    };
    struct cmsghdr *hdr = CMSG_FIRSTHDR(&msg);
    hdr->cmsg_level = SOL_SOCKET;
    hdr->cmsg_type = SCM_RIGHTS;
    hdr->cmsg_len = CMSG_LEN(sizeof(int));
    *(int *)CMSG_DATA(hdr) = mem;
    struct msghdr delayed = { .msg_iov = &iov, .msg_iovlen = 1 };
    CHECK(recvmsg(channel[0], &delayed, 0) == 1 && c == 'R');
    CHECK(sendmsg(sockets[0], &msg, 0) == 1);
    CHECK(recvmsg(sockets[1], &msg, 0) == 1);
    hdr = CMSG_FIRSTHDR(&msg);
    CHECK(hdr && hdr->cmsg_type == SCM_RIGHTS);
    int fd = *(int *)CMSG_DATA(hdr);
    CHECK(fd != mem);
    volatile int *shared = mmap(NULL, 4096, PROT_READ, MAP_SHARED, fd, 0);
    CHECK(shared != MAP_FAILED && *shared == 7);
    int db = open("/tmp/ffcheck.tmp", O_CREAT | O_TRUNC | O_RDWR, 0600);
    CHECK(db >= 0 && ftruncate(db, 4096) == 0);
    CHECK(pwrite(db, "A", 1, 123) == 1 && lseek(db, 0, SEEK_CUR) == 0);
    CHECK(fdatasync(db) == 0 && close(db) == 0);
    CHECK(rename("/tmp/ffcheck.tmp", "/tmp/ffcheck.db") == 0);
    db = open("/tmp/ffcheck.db", O_RDONLY);
    CHECK(db >= 0 && pread(db, &c, 1, 123) == 1 && c == 'A');
    CHECK(close(db) == 0 && unlink("/tmp/ffcheck.db") == 0);
    return 0;
}

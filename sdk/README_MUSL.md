# Yasmin OS — `musl` & `x86_64-unknown-yasmin-musl`

Este diretório contém a base inicial para compilar utilitários C estáticos com `musl` e binários Rust usando o target `sdk/x86_64-unknown-yasmin-musl.json`.

## Compilando um programa C estático com `musl-gcc`

```bash
musl-gcc -static -O2 -o hello.elf hello.c
```

Ou usando o stub mínimo `sdk/yasmin_musl_crt0.S`:

```bash
cc -nostdlib -static -O2 sdk/yasmin_musl_crt0.S hello.c -o hello.elf
```

## Compilando Rust com o target customizado

```bash
cargo +nightly build \
  -Z build-std=core,alloc \
  --target sdk/x86_64-unknown-yasmin-musl.json \
  --release
```

## Syscalls Linux ABI disponíveis para `musl`

- Processos & threads: `clone(56)` (flags bit-a-bit), `fork(57)`, `vfork(58)`, `execve(59)`, `wait4(61)`, `waitid(247)`, `exit(60)`, `exit_group(231)`
- Sincronização: `futex(202)` bloqueante (`WAIT`, `WAKE`, `WAIT_BITSET`, `WAKE_BITSET`, `REQUEUE`, `CMP_REQUEUE`, `WAKE_OP`) e wake em `CLONE_CHILD_CLEARTID`
- Sinais: `rt_sigaction(13)`, `rt_sigprocmask(14)`, `rt_sigreturn(15)`, `rt_sigtimedwait(128)`, `kill(62)`, `tgkill(234)`
- I/O & eventos: `poll(7)`, `ppoll(271)`, `epoll_create1(291)`, `epoll_ctl(233)`, `epoll_wait(232)`, `epoll_pwait(281)`, `eventfd2(290)`, `inotify_init(253)`, `inotify_init1(294)`, `inotify_add_watch(254)`, `inotify_rm_watch(255)`
- Arquivos & permissões: `open(2)`, `openat(257)`, `read(0)`, `write(1)`, `close(3)`, `fchmod(91)`, `fchown(93)`, `chmod(90)`, `chown(92)`, `symlink(88)`, `symlinkat(266)`, `readlink(89)`, `readlinkat(267)`, `statx(332)`
- Memória: `mmap(9)`, `mprotect(10)`, `munmap(11)`, `brk(12)`, `memfd_create(319)`

/*
 * Minimal AMD64 _start trampoline for static musl/C ELF64 binaries on Yasmin OS.
 * Stack layout at entry follows System V AMD64 ABI:
 *   [RSP]                = argc
 *   [RSP + 8]            = argv[0..] (NULL-terminated)
 *   [RSP + 8*(argc + 2)] = envp[0..] (NULL-terminated)
 */
.text
.global _start
.type _start, @function
_start:
    xor %rbp, %rbp
    mov (%rsp), %rdi          /* argc */
    lea 8(%rsp), %rsi         /* argv */
    lea 16(%rsp,%rdi,8), %rdx /* envp */
    and $-16, %rsp            /* align RSP to 16 bytes before call */
    call main

    /* exit_group(main_return_value) -> syscall 231 */
    mov %eax, %edi
    mov $231, %eax
    syscall
1:  hlt
    jmp 1b
.size _start, . - _start

# Roadmap — Yasmin OS

## Concluído
- [x] v0.1 — Boot AMD64 independente com Limine + ISO híbrida testada em notebook real (i5-8250U)
- [x] v0.2 — GDT, TSS, IDT, CPUID, PMM, VMM, Heap, APIC (100 Hz) + I/O APIC + Teclado PS/2
- [x] v0.3 — Mouse PS/2, Scanner PCI, Driver SATA AHCI e FAT32 em `C:\`
- [x] v0.4 — Compositor Windows Vista Aero Real (Blur 2-pass, Fonte Arial TrueType, Logo Roxo, Sidebar)
- [x] v0.5 — Ring 3 (`CPL=3`), `SYSCALL`/`SYSRET`, SSE2, Carregador Linux ELF64 e Bloco de Notas editável
- [x] v0.6 — Subsistema Windows PE32+ (`.EXE`) + IAT `KERNEL32.dll`
- [x] v0.7 — Relógio real CMOS RTC + `USER32.dll!MessageBoxA` + Escrita persistente SATA AHCI/FAT32
- [x] v0.8 — Apps Gráficos Ring 3 (`CALCWIN.EXE` com `USER32`/`GDI32` e `PAINT.ELF` Linux)
- [x] v0.9 — Leitor ACPI (`RSDP/XSDT/MADT`), SMP multi-core e Medidor de CPU % via `RDTSC`

## Próximos Passos (v1.0+)
- [ ] Escalonador Preemptivo Multi-Core (SMP) para vários processos Ring 3 simultâneos
- [ ] Porte de `musl` (libc Linux) para utilitários CLI padrão
- [ ] Expansão das DLLs Win32 (`KERNEL32`, `USER32`, `GDI32`) e suporte a DLLs em `C:\WINDOWS\SYSTEM32`
- [ ] Drivers USB (`xHCI`), Teclado `ABNT2`, Áudio Intel HDA e Rede

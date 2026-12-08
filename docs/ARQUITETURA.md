# Arquitetura Técnica — Yasmin OS (v0.9)

## Camadas do Kernel Híbrido
```text
+-------------------------------------------------------------------+
|  APPS EXTERNOS (RING 3 - CPL=3)                                   |
|  [ Linux ELF64: OLA.ELF, CALC.ELF, PAINT.ELF ]                    |
|  [ Windows PE64: OLAWIN.EXE, MENSAGEM.EXE, CALCWIN.EXE ]          |
+-------------------------------------------------------------------+
|  SUBSISTEMAS & COMPOSITOR                                         |
|  subsystems/linux.rs | subsystems/windows.rs | gui/ (Vista Aero)  |
+-------------------------------------------------------------------+
|  SERVIÇOS E DRIVERS (RING 0)                                      |
|  fs/fat32.rs (C:\ R/W) | drivers/ahci.rs | pci.rs | ps2 | rtc.rs  |
+-------------------------------------------------------------------+
|  NÚCLEO AMD64                                                     |
|  memory/ (PMM Bitmap, VMM PML4, Heap 2MB)                         |
|  arch/   (GDT/TSS, IDT, SYSCALL/SYSRET, APIC/IOAPIC, ACPI, SMP)   |
+-------------------------------------------------------------------+
```

## Mapa de Memória Virtual (AMD64)
- `0x0000_0000_0040_0000 .. 0x0000_7FFF_FFFF_F000`: Espaço isolado Ring 3 (`USER_ACCESSIBLE`), desmapeado e liberado ao encerrar cada processo.
  - `0x0000_0000_6FFF_0000`: Página de trampolins Win32 de 11 bytes (`mov r10, rcx; mov eax, op; syscall; ret`).
  - `0x0000_0000_7000_0000`: Pilha Ring 3 Linux (64 KB).
  - `0x0000_0000_7100_0000`: Pilha Ring 3 Windows (64 KB, alinhada à Microsoft x64 ABI).
  - `0x0000_0001_4000_0000`: Base padrão de imagens PE32+.
- `0xFFFF_8000_0000_0000+`: HHDM (Limine).
- `0xFFFF_FF00_0000_0000+`: Janela dedicada MMIO (`NO_CACHE`) para APIC, I/O APIC, ACPI e AHCI.
- `0xFFFF_FFFF_8000_0000+`: Kernel ELF64 (`yasmin-kernel`).

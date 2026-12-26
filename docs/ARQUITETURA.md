# Arquitetura Técnica — Yasmin OS (v1.0.0-rc.3)

## Camadas do Kernel Híbrido
```text
+----------------------------------------------------------------------+
|  APPS EXTERNOS (RING 3 - CPL=3)                                      |
|  [ Linux ELF64: estático/dinâmico glibc, Wayland, NetSurf, Firefox ] |
|  [ Windows PE32+: .EXE, .DLL reais, USER32/GDI32/ADVAPI32/WS2_32 ]   |
+----------------------------------------------------------------------+
|  SUBSISTEMAS, REDE & COMPOSITOR                                      |
|  subsystems/linux.rs | subsystems/windows.rs | gui/ (Vista Aero)     |
|  gui/wayland.rs      | net/ (TCP/IP + TLS 1.3) | packages.rs (ypkg)  |
+----------------------------------------------------------------------+
|  SERVIÇOS E DRIVERS (RING 0)                                         |
|  fs/ (VFS, FAT32, EXT2, GPT/MBR, .deb, installer)                    |
|  drivers/ (ahci, nvme, xhci, e1000/e1000e, virtio_net, audio,        |
|            wifi, pci, keyboard, mouse, rtc)                          |
+----------------------------------------------------------------------+
|  NÚCLEO AMD64                                                        |
|  memory/ (PMM Bitmap, VMM PML4, Heap, uaccess)                       |
|  arch/   (GDT/TSS, IDT, SYSCALL/SYSRET, APIC/IOAPIC, ACPI, SMP)      |
|  sched.rs (Multitarefa preemptiva com CR3 isolado por processo)      |
+----------------------------------------------------------------------+
```

## Mapa de Memória Virtual (AMD64)
- `0x0000_0000_0040_0000 .. 0x0000_7FFF_FFFF_F000`: Espaço isolado Ring 3 (`USER_ACCESSIBLE`), desmapeado e liberado ao encerrar cada processo.
  - `0x0000_0000_6FFF_0000`: Página de trampolins Win32 de 11 bytes (`mov r10, rcx; mov eax, op; syscall; ret`).
  - `0x0000_0000_7000_0000`: Pilha Ring 3 Linux (64 KB).
  - `0x0000_0000_7100_0000`: Pilha Ring 3 Windows (64 KB, alinhada à Microsoft x64 ABI).
  - `0x0000_0001_4000_0000`: Base padrão de imagens PE32+.
- `0xFFFF_8000_0000_0000+`: HHDM (Limine).
- `0xFFFF_FF00_0000_0000+`: Janela dedicada MMIO (`NO_CACHE`) para APIC, I/O APIC, ACPI, AHCI, NVMe e e1000/e1000e.
- `0xFFFF_FFFF_8000_0000+`: Kernel ELF64 (`yasmin-kernel`).

## Pilha de Rede
- Suporta **Intel `e1000`/`e1000e`** (MMIO DMA) e **VirtIO-Net Legacy/Transitional** (`1AF4:1000`, virtqueues RX/TX split 0.9.5 em I/O BAR0).
- Camada de seleção unificada em `net/mod.rs` (`nic_send_frame`, `nic_recv_frame`, `nic_link_up`).

## Segurança e Integridade
- Processos Ring 3 usam CR3 isolado, páginas W^X e políticas `pledge`/`unveil`.
- Pacotes locais mantêm SHA-256 em `C:\YASMIN\PKG.INI` e bloqueiam alterações cujo conteúdo não corresponda ao hash registrado.
- Antes de gravar uma mudança em `PKG.INI`, o kernel preserva uma cópia em `C:\YASMIN\PKG.BAK`; falhas de escrita restauram essa cópia.
- Pacotes `.deb` passam por validação de arquitetura, metadados, path traversal e scripts de manutenção antes da instalação.
- TLS usa certificados raiz curados e verificadores persistidos em `net/tls_verify.rs`; atualizações da trust store devem ocorrer com revisão e hash do artefato.
- A Central de Backup restaura estado persistido em `C:\YASMIN\BACKUP.INI` para os principais arquivos de configuração do sistema.

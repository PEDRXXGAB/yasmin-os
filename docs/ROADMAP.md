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
- [x] v1.0 — Multitarefa Preemptiva Real (`CR3` isolado por processo, `FXSAVE`/`FXRSTOR`, isolamento de falhas `#PF`/`#GP`, compositor Aero multi-janelas simultâneas, `MONITOR.ELF`, `ps` e `kill`)
- [x] v1.1 — VFS Completo (`open`/`read`/`write`/`close`/`lseek`/`stat`/`getdents64`/`mkdir`/`unlink`/`dup2`/pipes), APIs Win32 de arquivos (`CreateFileA`/`ReadFile`/`WriteFile`), `argc`/`argv`, utilitários Ring 3 (`LS.ELF`, `CAT.ELF`, `WC.ELF`, `WINVFS.EXE`), leitor de partições `GPT/MBR` e `install`
- [x] v1.2 — Desktop Aero Interativo (Redimensionamento pelas bordas, menus de contexto com botão direito, seletor `Alt+Tab` com vidro Aero, tecla Windows e `NOTEPAD.ELF` em Ring 3 conectado ao VFS)
- [x] v1.3 — Rede TCP/IP & Hardware: Driver Intel `e1000`/`e1000e` DMA (`8086:10D3`), pilha `ARP`/`IPv4`/`ICMP`/`UDP`/`DHCP`/`DNS`/`TCP`/`HTTP`, comandos `ipconfig`/`dhcp`/`ping`/`http` e teclado `ABNT2`
- [x] v1.4 — Carregador dinâmico de `.DLL` reais em `C:\WINDOWS\SYSTEM32` (`.reloc` + Export Table + `DllMain` -> `YASMINRT.DLL` / `DLLTEST.EXE`) e SDK `yasmin_libc.h` (`malloc`, `printf`, `fopen`/`fwrite`)
- [x] v1.5 — Sockets TCP/TLS 1.3 (`embedded-tls` `no_std`) para Ring 3 + `WS2_32.DLL` + Navegador Gráfico (`BROWSER.ELF`) + Instalador Gráfico de Boot UEFI/Limine direto em SSD/HD (`SETUP.ELF` gravando `BOOTX64.EFI`/`YASMIN.ELF`/`limine.conf` na `EFI_SYSTEM` GPT)

## Em andamento / Concluído até 1.0.0-rc.2
- [x] Drivers USB `xHCI`, `NVMe`, `SATA AHCI`, `Intel AC'97`/`HDA`, `e1000`/`e1000e` e `virtio_net.rs` (virtqueues RX/TX split 0.9.5 + `nic_link_up()`)
- [x] Subsistema Linux ELF64 dinâmico (`glibc`, `EXT2`, Wayland, `SYS_execve`, `SYS_futex`, `SYS_wait4`, `.deb` / `ypkg`) e apps experimentais (Firefox ESR, NetSurf, LibreOffice)
- [x] Release Candidate 1 (`1.0.0-rc.1`) — zero warnings no kernel Rust, versão unificada via `CARGO_PKG_VERSION`, proteção ESP/OTA no instalador e CI 17/17 PASS
- [x] Release Candidate 2 (`1.0.0-rc.2`) — **Modo Tablet (Tela Inicial em blocos)** com rolagem horizontal, Live Tiles, menus rápidos e seleção no OOBE / Menu Iniciar / Painel de Controle; **Lote 1 de otimizações de RAM/CPU** (redesenhos regionais, blur em faixas com ponto fixo, LUT de sombras 7× mais rápida, liberação de cache de previews, zero `z_order.clone()`, loop ocioso em 0,3% CPU); identidade visual Aero roxo refinada; tela de boot roxa e som de login AC'97; endurecimento do instalador `.deb` e syscalls Linux (`waitid`, `shutdown`, `kill`)

## Próximos Passos (pós 1.0.0)
- [ ] Atualizar `sha2` (`0.10.9`) em conjunto com `pbkdf2`/`digest` via `cargo update` para eliminar aviso de `future-incompat`
- [x] Removido `disk_c.tar` (~89 MB, tarball acidental contendo `disk_c.img`, `yasmin-os.iso` e `.git/`) do repositório
- [ ] Suporte MMIO (VirtIO 1.0 modern `1AF4:1041`) no `virtio_net.rs`
- [ ] Porte completo de `musl` libc / `rustc` target `x86_64-unknown-yasmin` e balanceamento multi-core SMP (`swapgs`)

# Yasmin OS — Walkthrough da Arquitetura (1.0.0-rc.1)

Este guia explica passo a passo como o **Yasmin OS** funciona internamente — desde o primeiro byte carregado pelo UEFI até o compositor **Windows Vista Aero**, o subsistema **Linux (`glibc -static` + `/proc` + `/ram`)**, o subsistema **Windows (`PE32+ .EXE`/`.DLL`)** e a pilha **TCP/IP + TLS 1.3 + HTTPd/FTPd**.

---

## 1. Boot UEFI + Limine (`boot/limine.conf` → `kernel/src/main.rs`)
- O bootloader **Limine** carrega o kernel `x86_64-unknown-none` em modo longo 64-bit, entrega o mapa de memória física, o *Higher Half Direct Map* (`HHDM`), o framebuffer UEFI GOP 32-bit, as tabelas **ACPI** (`RSDP`) e acorda os núcleos secundários via **SMP**.
- Módulos embutidos (`BOOTX64.EFI`, `yasmin-kernel`, `limine.conf`) são registrados no instalador (`kernel/src/fs/installer.rs`) para gravar boot UEFI nativo diretamente na partição `EFI_SYSTEM` de um HD/SSD real.

## 2. CPU, Interrupções & Memória (`arch/` e `memory/`)
- **GDT / TSS / IDT:** Tabela de descritores com segmentos Ring 0 e Ring 3, pilha IST dedicada para *Double Fault*, e handlers isolados que encerram apenas o processo infrator em caso de `#PF` ou `#GP`.
- **ACPI MADT + Local APIC + I/O APIC + SMP:** Descobre dinamicamente o endereço físico do I/O APIC, calibra o *LAPIC Timer* a 100 Hz (10 ms por tick) e coloca todos os núcleos da CPU online.
- **PMM + VMM (`CR3` Isolado):** Alocador físico de páginas 4 KB + gerenciador virtual onde cada processo Ring 3 recebe sua própria `PML4` (`CR3`), com `FXSAVE`/`FXRSTOR` SSE2 e fatias preemptivas de 20 ms (`kernel/src/sched.rs`).

## 3. Drivers Bare-Metal (`kernel/src/drivers/`)
- **Armazenamento:** `SATA AHCI` DMA 48-bit (`ahci.rs`) + `NVMe` SSD Admin/IO Queues (`nvme.rs`) + sonda `ext2`/`exFAT` e `USB Mass Storage` (`extra_fs.rs`).
- **Entrada & USB:** `PS/2` (teclado ABNT2 com acentos e *dead keys*, mouse com Scroll Wheel `ImPS/2`) + controlador `USB xHCI` (`xhci.rs`) com enumeração de portas HID e Mass Storage.
- **Áudio:** `Intel AC'97` DMA (`audio.rs`), `Intel HD Audio (HDA)` Output Stream e fallback universal `PC Speaker`.
- **Rede:** `Intel e1000`/`e1000e` (`e1000.rs`) + `VirtIO-Net` (`virtio_net.rs`).

## 4. VFS Unificado, FAT32, `/proc` e RAMDisk `/ram` (`kernel/src/fs/`)
- **VFS (`vfs.rs`):** Unifica caminhos Unix (`/linux/busybox.elf`) e Windows (`C:\WINDOWS\REGDEMO.EXE`), pipes (`|`), redirecionamentos (`>`, `<`), `/dev/null`, `/dev/zero`, `/dev/urandom`, `/proc/cpuinfo`, `/proc/meminfo`, `/proc/uptime` e **RAMDisk `/ram`** (funciona inclusive em modo Live ISO sem disco físico!).
- **FAT32 + GPT (`fat32.rs`, `partition.rs`):** Leitura e escrita persistente com LFN (nomes longos) em partições UEFI GPT.

## 5. Pilha TCP/IP, TLS 1.3 & Servidores Ring 3 (`kernel/src/net/`)
- **TCP/IP Nativo (`net/mod.rs`):** Ethernet II, ARP, IPv4, ICMP (`ping`), UDP/DHCP automático, DNS (`nslookup`), **TCP Cliente (`connect`)** e **TCP Servidor (`accept`)**.
- **TLS 1.3 (`net/socket.rs`):** Handshake HTTPS `no_std` via `embedded-tls` usado pelo **Yasmin Explorer v5** (`BROWSER.ELF`, com redirects `301`/`302` e aba Downloads) e pelo **Yasmin Update** (GitHub API).
- **Servidores Ring 3:** `HTTPD.ELF` (porta 80, acessível via `http://localhost:8080`) e `FTPD.ELF` (porta 21, acessível via `localhost:2121`).

## 6. Subsistemas Linux (`ELF64`) & Windows (`PE32+`) (`kernel/src/subsystems/`)
- **Linux ABI (`linux.rs`):** Configura `auxv` (`AT_PHDR`, `AT_PAGESZ`, `AT_RANDOM`), `IA32_FS_BASE` via `arch_prctl`, `mmap`, `writev`, `ioctl`, `uname`, `getrandom`, `clone`/`futex` — permitindo executar **binários Linux reais compilados com `gcc -O2 -static` (`glibc`)** como `LINUXRL.ELF` e `BUSYBOX.ELF`!
- **Windows PE32+ (`windows.rs`):** Carrega `.EXE` e `.DLL` 64-bit com `.reloc`, `Export Directory`, `KERNEL32`/`USER32`/`GDI32`/`ADVAPI32`/`WS2_32`, **Registro do Windows persistente** (`C:\WINDOWS\REGISTRY.INI`), Unicode UTF-16 (`MessageBoxW`, `CreateFileW`), `LoadLibrary`/`GetProcAddress` e o analisador `winprobe`.

## 7. Compositor Windows Vista Aero & Apps (`kernel/src/gui/`)
- **DWM Aero:** Backbuffer 32-bit, desfoque em vidro fosco, cores de vidro personalizáveis + **Obsidian Dark**, animações *ease-out*, **WinFlip 3D**, **Aero Snap**, **Aero Peek**, **Bolhas Aero**, **OOBE Live ISO**, **Login Multi-Usuário** e bandeja completa (**Bateria + Planos de Energia**, **Wi-Fi/Hotspot**, **Bluetooth**, **Áudio**, **Central de Notificações**).
- **Apps Integrados:** Explorador com barra azul/`CHKDSK`/`.ZIP`, **Yasmin Calc** (`.CSV` + `=SOMA`/`=MEDIA`), **Gerenciador de Tarefas (`Ctrl+Shift+Esc`)**, **Gerenciador de Discos GPT**, **Media Player 11**, **Yasmin Store**, **Yasmin Update OTA**, **Teclado Virtual (OSK)**, **Yasmin Piano Aero**, **Emulador CHIP-8**, **Snake**, **Paint v2**, **Pong Win32** e **Campo Minado**.

## 8. Como Escrever um App para o Yasmin OS
- **Em C (Linux):** use `#include <stdio.h>` com `gcc -O2 -static` ou syscalls diretas `500..517` (veja `apps_linux/`).
- **Em Rust:** importe o crate `sdk/yasmin-user` (`create_window`, `fill_rect`, `present`, `play_tone`, `tcp_accept`).
- **Em C (Windows):** compile com `x86_64-w64-mingw32-gcc` (veja `apps_windows/`).

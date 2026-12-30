<div align="center">

# Yasmin OS

### Sistema Operacional AMD64 Independente escrito do zero em Rust

**Sem kernel Linux • Sem Windows NT • Sem Unix — com 3 Interfaces Oficiais (`Aero`, `Aurora`, `Hyper`) + Modo Tablet, Subsistema Win32 PE32+, Compatibilidade Linux ELF64 (`glibc` + `EXT2` + Wayland) e Instalador UEFI/GPT**

<p>
  <a href="https://github.com/PEDRXXGAB/yasmin-os/releases/tag/v1.1.0"><img src="https://img.shields.io/badge/release-v1.1.0%20Guard-7c3aed?style=for-the-badge" alt="Release v1.1.0 Guard Edition"></a>
  <a href="https://github.com/PEDRXXGAB/yasmin-os/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/PEDRXXGAB/yasmin-os/build.yml?branch=main&style=for-the-badge&label=CI%20Build" alt="CI Build"></a>
  <img src="https://img.shields.io/badge/arch-x86__64%20(AMD64)-2563eb?style=for-the-badge" alt="AMD64">
  <img src="https://img.shields.io/badge/lang-Rust%20no__std-ea580c?style=for-the-badge" alt="Rust no_std">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPLv3-16a34a?style=for-the-badge" alt="GPLv3"></a>
</p>

<p>
  <a href="#-interfaces-gráficas">Interfaces</a> •
  <a href="#-galeria-de-capturas">Galeria</a> •
  <a href="#-pacote-de-melhorias-176-no-kernel-e-subsistemas">Melhorias #1–#76</a> •
  <a href="#-arquitetura-por-camadas">Arquitetura</a> •
  <a href="#-como-compilar-e-testar">Como Testar</a> •
  <a href="docs/ARQUITETURA.md">Docs Técnicas</a> •
  <a href="docs/ROADMAP.md">Roadmap</a>
</p>

<br>

<img src="docs/screenshots/desktop-aero.png" alt="Yasmin OS — Desktop Aero Tradicional (1280×800)" width="92%">

<sub><em>Capturas reais do Yasmin OS rodando em 1280×800 no QEMU com três interfaces selecionáveis no OOBE: <b>Aero</b> (Windows Vista), <b>Aurora</b> (KDE Plasma 6 / Breeze) e <b>Hyper</b> (Googlebook OS / Material You).</em></sub>

</div>

---

## Interfaces Gráficas

| Aero (Windows Vista) | Aurora (KDE Plasma 6 / Breeze) | Hyper (Googlebook OS / Material You) |
| :---: | :---: | :---: |
| <img src="docs/screenshots/desktop-aero.png" alt="Yasmin OS Aero" width="100%"> | <img src="docs/screenshots/aurora-desktop.png" alt="Yasmin OS Aurora" width="100%"> | <img src="docs/screenshots/hyper-desktop.png" alt="Yasmin OS Hyper" width="100%"> |
| Vidro translúcido, barra lateral de gadgets e barra de tarefas clássica. | Painel flutuante Breeze, tema escuro padrão e explorador Dolphin. | Barra superior minimalista, dock flutuante, widgets Material You e 8 temas dinâmicos. |

---

## Galeria de Capturas

### Novidades da `v1.1.0 — Guard Edition` (Capturas Reais QEMU)

<table>
  <tr>
    <td width="33%" align="center">
      <img src="docs/screenshots/yasmin-guard.png" alt="Yasmin Guard 1.0 + Routines" width="100%"><br>
      <b>Yasmin Guard 1.0 &amp; Routines</b><br>
      <sub>Perfis de Firewall, Lockdown de emergência, auditoria e automações <code>ROUTINES.INI</code>.</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/perf-hud.png" alt="HUD de Desempenho Win+G" width="100%"><br>
      <b>HUD de Desempenho (<code>Win+G</code>)</b><br>
      <sub>CPU, RAM, RX/TX, taxa real de hits do Slab Allocator, HugePages 2 MiB e PageCache.</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/shell-switcher.png" alt="Seletor Instantâneo Ctrl+Alt+S" width="100%"><br>
      <b>Seletor de Interface (<code>Ctrl+Alt+S</code>)</b><br>
      <sub>Troca instantânea entre Aero, Aurora, Hyper e Modo Tablet com prévia visual.</sub>
    </td>
  </tr>
</table>

### Bootloader, Multitarefa & Experiência Aero

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/bootloader-vista.png" alt="Tela de Boot do Yasmin OS" width="100%"><br>
      <b>Bootloader UEFI GOP</b><br>
      <sub>Barra de progresso roxa estilo Vista com créditos <em>© Programado por Pedro Gabriel Pereira da Silva</em>.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/apps-multitask.png" alt="Multitarefa no Yasmin OS" width="100%"><br>
      <b>Multitarefa Preemptiva Real</b><br>
      <sub>Processos Ring 3 isolados por <code>CR3</code> rodando lado a lado no compositor Aero.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/control-panel-vista.png" alt="Painel de Controle Vista" width="100%"><br>
      <b>Painel de Controle Vista</b><br>
      <sub>Barra verde-petróleo, categorias clássicas e alternância direta Aero ↔ Aurora ↔ Hyper ↔ Tablet.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/explorer-vista.png" alt="Gerenciador de Arquivos Vista" width="100%"><br>
      <b>Explorador de Arquivos Vista</b><br>
      <sub>Abas, painel lateral azul-gelo, prévia de arquivos e seleção em pílula azul-vidro.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/wallpapers-vista.png" alt="Galeria de Papéis de Parede" width="100%"><br>
      <b>Papéis de Parede & Personalização</b><br>
      <sub>Coleções <b>Vista Clássico</b> e <b>Vista Beta (7)</b> com prévia ao vivo e controle de vidro.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/start-menu-aero.png" alt="Menu Iniciar Aero" width="100%"><br>
      <b>Menu Iniciar Aero</b><br>
      <sub>Busca instantânea, duas colunas de atalhos e alternância em 1 clique para o Modo Tablet.</sub>
    </td>
  </tr>
</table>

### Hyper (Googlebook OS / Material You) & Aurora (KDE Plasma / Breeze)

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/hyper-drawer.png" alt="App Drawer Hyper 4x4" width="100%"><br>
      <b>App Drawer Hyper (4×4)</b><br>
      <sub>Busca unificada, chips de categoria coloridos, fixação no dock e atalhos rápidos de energia.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/aurora-kickoff.png" alt="Menu Iniciar Kickoff Aurora" width="100%"><br>
      <b>Menu Iniciar Kickoff (Aurora)</b><br>
      <sub>Barra lateral arredondada, busca instantânea e ações de energia estilo Breeze.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/aurora-dolphin.png" alt="Explorador estilo Dolphin" width="100%"><br>
      <b>Explorador estilo Dolphin (Aurora)</b><br>
      <sub>Painel <em>Locais</em> (Computador, Linux, Windows, Yasmin OS, Lixeira e D:) e barra plana.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/oobe-mode.png" alt="OOBE Modo Tablet" width="100%"><br>
      <b>OOBE — Escolha de Modo</b><br>
      <sub>Configuração guiada de conta, aparência, acessibilidade e apps iniciais.</sub>
    </td>
  </tr>
</table>

### Assistente OOBE & Modo Tablet

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/oobe-aurora.png" alt="OOBE Aurora" width="100%"><br>
      <b>OOBE — Selecionando Aurora</b><br>
      <sub>Cards arredondados, barra de progresso e prévia ao vivo da interface.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/oobe-hyper.png" alt="OOBE Hyper" width="100%"><br>
      <b>OOBE — Selecionando Hyper</b><br>
      <sub>Destaque dinâmico índigo e revisão clicável para editar qualquer escolha.</sub>
    </td>
  </tr>
  <tr>
    <td width="33%" align="center">
      <img src="docs/screenshots/tablet-start.png" alt="Modo Tablet Tela Inicial" width="100%"><br>
      <b>Tela Inicial em Blocos</b><br>
      <sub>Live Tiles sem barra lateral.</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/tablet-scroll.png" alt="Modo Tablet Rolagem Horizontal" width="100%"><br>
      <b>Rolagem Horizontal</b><br>
      <sub>Produtividade, Internet e medidores.</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/tablet-tray.png" alt="Modo Tablet Bandeja" width="100%"><br>
      <b>Bandeja & Menus Rápidos</b><br>
      <sub>Bateria, Rede, Bluetooth e Áudio.</sub>
    </td>
  </tr>
</table>

---

## Pacote de Melhorias #1–#76 (no Kernel e Subsistemas)

> Compilado (`yasmin-os.iso` `44 MB` + `disk_c.img` `166 MB` GPT) e **testado em boot real no QEMU 10.2.1 (OVMF UEFI, 2 CPUs, 1 GB RAM)** com **zero panics/falhas** e `ACPI FADT` detectando `PM1a=0x604 | S5=true | S3=Some(4)`. As 5 capturas principais (`desktop-aero.png`, `start-menu-aero.png`, `explorer-vista.png`, `apps-multitask.png` e `oobe-mode.png`) foram geradas diretamente desta build.

```text
=== Yasmin OS 1.0.0-rc.3 (AMD64 Rust Kernel + Aero + Wayland + Win32) ===
[SEC] CPU Mitigations: WP=true SMEP=false SMAP_CAP=false UMIP=false NX=true
[VMM] KERNEL_CR3=0x3bb86000 | PML4[0..256] pronta para espacos isolados por processo!
[SCHED] Escalonador preemptivo Ring 3 ativo (ate 192 processos simultaneos)!
[ACPI] RSDP rev=2 OEM='BOCHS' | MADT=true | CPUs=2 | I/O APIC=0xfec00000 | PM1a=0x604 | S5=true | S3=Some(4) | TZ=0
[SMP] 2 de 2 nucleos/threads CPU acordados e online! (BSP LAPIC_ID=0)
[APIC] LAPIC Timer calibrado: 637323 ticks/10ms (100 Hz)
[OK] Desktop Multitarefa Yasmin OS 1.0.0-rc.3 pronto!
```

### Kernel, CPU, Memória & Energia (`#1–#10`)
- **SMP & Per-CPU (`swapgs`):** `PerCpuData` alinhado em 64 B (`MAX_CPUS = 16`) em `IA32_KERNEL_GS_BASE`, backoff de baixo consumo (`HLT`) nos APs e contador atômico `RUNNABLE_TASKS`.
- **Escalonador MLFQ dinâmico:** `nice` (`-20..19`), 3 níveis de prioridade com fatias variáveis (`2`/`3`/`5` ticks), boost interativo ao acordar janelas GUI e anti-starvation a cada 2 s.
- **Tickless Idle (LAPIC):** modo one-shot automático em ociosidade absoluta mantendo IRQs PS/2 ativas.
- **Memória avançada:** **Copy-on-Write (`CoW`)** no `fork()`, suporte a **Huge Pages (`2 MiB`)**, **Slab Allocator** (`16..2048 B`) na frente do `LockedHeap` e **demand paging anônimo** para `mmap` grandes.
- **Crash Dump & ACPI:** backtrace seguro por `RBP` (até 12 frames) com persistência deferida em `C:\YASMIN\CRASHES\LAST.TXT`, além de parse de **ACPI `FADT` (`FACP`) / `DSDT`** com `shutdown()` (`S5`), `enter_sleep_s3()` (`S3`) e contagem de zonas térmicas.

### Segurança & Hardening (`#11–#20`)
- **`sha2` `0.10.9`** confirmado no `Cargo.lock`, **`CR4.SMAP` + `SmapGuard` (`STAC`/`CLAC`)** em `uaccess.rs` e **KASLR básico** na base inicial do heap.
- **Stack canary aleatório** por tarefa Ring 3 verificado em cada troca de contexto + **zeroize volátil** (`zeroize_string()`) para buffers de senha.
- **TLS & Firewall:** denylist SHA-256 de revogação de certificados (`tls_verify.rs`), **rate limit** (`10/s`) para eventos bloqueados no log de auditoria e **visualizador do Log de Auditoria** dentro da janela do Firewall.
- **Sandbox & Pacotes:** `check_pledge_with_audit()` com fila de alertas + cálculo/verificação **SHA-256** em todo pacote `.deb`.

### Drivers, Hardware & VFS (`#21–#31`)
- **VirtIO:** scanner de capacidades PCI **VirtIO 1.0 modern (`1AF4:1041`)** em `virtio_net.rs` e novos módulos de descoberta **`virtio_gpu.rs` (`1AF4:1050`)** e **`virtio_blk.rs` (`1AF4:1001` / `1042`)**.
- **Áudio & USB:** resumo de codecs **Intel HDA**, mixer PCM por aplicativo (`AppAudioStream`), monitoramento **hotplug xHCI (`PORTSC.CSC`)**, mapeamento HID Consumer Control (volume/brilho/mídia) e **LEDs reais PS/2** (`0xED`).
- **Display, Wi-Fi & Cache:** perfis de resolução/HiDPI (`1024×768` até `2560×1440`), abstração `NetDevKind` + detecção PCI Wi-Fi e **Page Cache unificado no VFS** (`64 × 4 KiB` com tracking de `dirty` e métricas).

### Sistemas de Arquivos, Rede, Linux/Wayland, Win32 & Compositor (`#32–#76`)
- **FS & OTA (`#32–#40`):** status/cache `EXT2`, geometria `exFAT`, desmontagem segura `D:\`, `check_consistency()` FAT32, tabela de symlinks, helpers `.tar.gz` reutilizáveis, watchers recursivos no VFS, cotas por usuário em `acl.rs` e rollback dual-slot `OTA0/OTA1.CFG`.
- **Rede (`#41–#50`):** `ipv6_ready()`, cache DNS com TTL real, estimador **TCP RTT/RTO (RFC 6298)**, decoder HTTP **`Transfer-Encoding: chunked`**, rastreamento de lease DHCP (T1 50%), **loopback `127.0.0.1` zero-copy**, **SNTP/NTP (UDP 123)** + conversão Unix→RTC, base SSH (banner + validação pubkey), relatório `netstat` e gerenciador de downloads com `Range: bytes=`.
- **Linux ABI & Wayland (`#51–#60`):** spec de target **`sdk/x86_64-unknown-yasmin.json`**, backoff cooperativo de `poll`, **`strace` por PID**, base `inotify` via VFS watcher, `protocol_capabilities()` (`zxdg_decoration_manager_v1` server-side), clipboard bidirecional, fila **drag-and-drop (`DND_URI_QUEUE`)**, mapeador **ABNT2 → XKB**, stub ALSA/Pulse e `parse_depends_list()` / `remove_deb()`.
- **Win32 PE32+ (`#61–#70`):** localização de recursos `.rsrc`, variáveis de ambiente padrão (`PATH`, `USERPROFILE`, `TEMP`, `WINDIR`, `COMSPEC`, `OS`) e `WinCompatProfile` (`wincompat` por `.EXE` com DPI e hint `WS2` não-bloqueante).
- **Compositor & UI (`#71–#76`):** `DamageTracker` unificado, cache `ab_glyph` limitado (`1024` glifos), delta-time inteiro + `ease_out_cubic()`, curva `gamma_boost_alpha()` e novo módulo **`gui::cursor`** (`Arrow`, `IBeam`, `Resize*`, `Crosshair`, `Wait`, `Hand`).

---

## Arquitetura por Camadas

| Camada | O que o Yasmin OS implementa do zero em Rust |
| :--- | :--- |
| **Kernel & CPU** | AMD64 `no_std`, GDT/TSS/IDT, `CR3` isolado por processo, escalonador preemptivo MLFQ (100 Hz LAPIC + I/O APIC + Tickless), `swapgs` per-CPU, CoW, Slab Allocator, Huge Pages 2 MiB, ACPI `FADT`/`S5`/`S3`, CSPRNG SHA-256. |
| **Compositor & UI** | Compositor próprio com vidro Aero, temas Claro/Escuro, **Aero**, **Aurora**, **Hyper** (8 temas Material You) e **Modo Tablet**, fonte TrueType Arial (`ab_glyph` com cache limitado), `DamageTracker`, `gui::cursor` e 35+ apps nativos. |
| **Compatibilidade Linux** | Loader ELF64 estático e dinâmico (`glibc` `ld-linux-x86-64.so.2` + `libc.so.6`), VFS unificado com Page Cache, symlinks e watchers, `EXT2` streaming, `clone`/`futex`/`epoll`/`execve`, `.deb` com SHA-256 e compositor **Wayland (`wayland-0`)**. |
| **Compatibilidade Win32** | Loader `PE32+` (`.EXE`/`.DLL`, `.reloc`, IAT, `.rsrc`), `KERNEL32`, `USER32`, `GDI32`, `ADVAPI32`, `WS2_32`, Registro persistente (`C:\WINDOWS\REGISTRY.INI`) e perfis `WinCompatProfile`. |
| **Rede & Segurança** | Drivers `e1000`/`e1000e` e `VirtIO-Net` (+ probe 1.0 modern), TCP/IP + IPv6 RA/SLAAC, **TLS 1.3** (`embedded-tls` + denylist SHA-256), DNS TTL, NTP, loopback zero-copy, Firewall com rate limit/audit, `pledge`/`unveil`, `SMEP`/`SMAP` e `YVLT` v2 Encrypt-then-MAC. |
| **Armazenamento & Áudio** | `SATA AHCI`, `NVMe`, `VirtIO-Blk`, `USB xHCI` (HID + hotplug), `FAT32` R/W com LFN, `EXT2`, `exFAT`, instalador gráfico UEFI/GPT com dual-slot OTA, `Intel AC'97`, `Intel HDA`, PC Speaker e mixer PCM por app. |

---

## Como Compilar e Testar

### 1. Baixar a ISO pronta (mais rápido)

Baixe `yasmin-os.iso` (ou `yasmin-os-full.iso` com Firefox ESR embutido) na página de [Releases do GitHub (`v1.0.0-rc.3.1`)](https://github.com/PEDRXXGAB/yasmin-os/releases/tag/v1.0.0-rc.3.1) e execute no QEMU:

```bash
qemu-system-x86_64 -M q35 -enable-kvm -cpu host -smp 2 -m 1024M \
  -vga std -audiodev pa,id=snd0 -device AC97,audiodev=snd0 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -cdrom yasmin-os.iso -nic user,model=e1000e
```

### 2. Compilar do zero (Ubuntu / Debian / WSL2)

```bash
sudo apt update
sudo apt install -y build-essential git curl nasm xorriso mtools gdisk e2fsprogs \
  qemu-system-x86 ovmf fonts-liberation gcc-mingw-w64-x86-64 python3-pil
git clone https://github.com/limine-bootloader/limine.git --branch=v10.x-binary --depth=1 limine
make -C limine
./scripts/run.sh
```

### 3. Gravar em Pendrive Real (UEFI / Legacy)

1. Grave `yasmin-os.iso` com **Rufus** (modo **DD**) ou `./scripts/flash-usb.sh`.
2. Desative o **Secure Boot** na BIOS/UEFI e inicie pelo pendrive.

### Atalhos Úteis

| Atalho | Ação |
| :--- | :--- |
| `Win` | Menu Iniciar (Aero / Aurora), App Drawer (Hyper) ou Tela Inicial (Tablet) |
| `Win+E` / `Win+R` / `Win+D` | Explorador de Arquivos / Executar (`oobe`, `firefox`, `cmd`, ...) / Área de Trabalho |
| `Alt+Tab` / `Win+Tab` | Alternador de janelas / WinFlip 3D |
| `Ctrl+Shift+Esc` | Gerenciador de Tarefas |
| `Win+L` / `Win+V` / `Win+Shift+S` | Bloquear sessão / Histórico do Clipboard / Captura de área |
| `F11` | Imprime telemetria `[PERF]` na porta serial |

---

## Documentação Adicional

- [docs/ARQUITETURA.md](docs/ARQUITETURA.md) — visão detalhada do kernel, memória e drivers
- [docs/APPS.md](docs/APPS.md) — catálogo completo de aplicativos nativos, Linux e Win32
- [docs/CONFIG.md](docs/CONFIG.md) — opções de configuração (`CONFIG.INI`) e flags do ambiente
- [docs/ROADMAP.md](docs/ROADMAP.md) — histórico de entregas e próximos marcos
- [WALKTHROUGH.md](WALKTHROUGH.md) — passo a passo do boot até os subsistemas Ring 3

---

## Licença

Distribuído sob **GNU GPLv3** — consulte [LICENSE](LICENSE).

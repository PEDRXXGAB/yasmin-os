<div align="center">

# Yasmin OS

### Sistema Operacional AMD64 Independente escrito do zero em Rust

**Sem kernel Linux • Sem Windows NT • Sem Unix — com Compositor Aero & Modo Tablet próprios, Subsistema Win32 PE32+, Compatibilidade Linux ELF64 (`glibc` + `EXT2` + Wayland) e Instalador UEFI/GPT**

<p>
  <a href="https://github.com/PEDRXXGAB/yasmin-os/releases/tag/v1.0.0-rc.3.1"><img src="https://img.shields.io/badge/release-v1.0.0--rc.3.1-7c3aed?style=for-the-badge" alt="Release v1.0.0-rc.3.1"></a>
  <a href="https://github.com/PEDRXXGAB/yasmin-os/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/PEDRXXGAB/yasmin-os/build.yml?branch=main&style=for-the-badge&label=CI%20Build" alt="CI Build"></a>
  <img src="https://img.shields.io/badge/arch-x86__64%20(AMD64)-2563eb?style=for-the-badge" alt="AMD64">
  <img src="https://img.shields.io/badge/lang-Rust%20no__std-ea580c?style=for-the-badge" alt="Rust no_std">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPLv3-16a34a?style=for-the-badge" alt="GPLv3"></a>
</p>

<p>
  <a href="#-interface-gráfica">Interface Gráfica</a> •
  <a href="#-novidades-da-v100-rc31">Novidades RC3.1</a> •
  <a href="#-recursos-e-arquitetura">Recursos</a> •
  <a href="#-como-compilar-e-testar">Como Testar</a> •
  <a href="docs/ARQUITETURA.md">Arquitetura</a> •
  <a href="docs/APPS.md">Catálogo de Apps</a> •
  <a href="docs/ROADMAP.md">Roadmap</a>
</p>

<br>

<img src="docs/screenshots/desktop-aero.png" alt="Yasmin OS 1.0.0-rc.3.1 — Desktop Aero Tradicional" width="92%">

<sub><em>Yasmin OS 1.0.0-rc.3.1 rodando em 1280×800 com três interfaces oficiais selecionáveis no OOBE: <b>Aero</b> (Windows Vista), <b>Aurora</b> (KDE Plasma 6 / Breeze) e <b>Hyper</b> (Googlebook OS / Material You).</em></sub>

</div>

---

## Interface Gráfica

O **Yasmin OS** combina a estética clássica do **Windows Vista Aero** (no bootloader, área de trabalho, Painel de Controle, Gerenciador de Arquivos e papéis de parede) com o novo **Modo Tablet em blocos**, selecionável no **OOBE**, no **Menu Iniciar** e no **Painel de Controle**:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/bootloader-vista.png" alt="Tela de Boot do Yasmin OS" width="100%">
      <br>
      <b>Bootloader (Tela de Inicialização)</b><br>
      <sub>Barra de progresso roxa estilo Vista com créditos <em>© Programado por Pedro Gabriel Pereira da Silva</em> em framebuffer UEFI GOP.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/desktop-aero.png" alt="Desktop Aero — Windows Vista Aurora" width="100%">
      <br>
      <b>Desktop Aero (Windows Vista Aurora)</b><br>
      <sub>Papel de parede Aurora Vista, vidro translúcido, barra de tarefas clássica, prévia Aero Peek e barra lateral de gadgets.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/control-panel-vista.png" alt="Painel de Controle estilo Windows Vista" width="100%">
      <br>
      <b>Painel de Controle (Estilo Windows Vista)</b><br>
      <sub>Barra de comando verde-petróleo, categorias clássicas, seleção em pílula azul-vidro Vista e alternância direta Aero ↔ Tablet.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/explorer-vista.png" alt="Gerenciador de Arquivos estilo Windows Vista" width="100%">
      <br>
      <b>Gerenciador de Arquivos (Explorador Vista)</b><br>
      <sub>Navegação com abas, painel lateral azul-gelo (Links Favoritos e Pastas), prévia de arquivos e seleção azul-vidro Vista.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/wallpapers-vista.png" alt="Galeria de Papéis de Parede — Vista Clássico e Vista Beta" width="100%">
      <br>
      <b>Papéis de Parede & Personalização Vista</b><br>
      <sub>Coleções <b>Vista Clássico</b> (Aurora, Oceano, Esmeralda) e <b>Vista Beta (7)</b> com prévia ao vivo, modos Preencher/Ajustar/Centralizar e controle de vidro.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/tablet-start.png" alt="Modo Tablet — Tela Inicial em Blocos" width="100%">
      <br>
      <b>Modo Tablet (Tela Inicial em Blocos)</b><br>
      <sub>Inspirado no Windows 8 / Windows 10 Tablet: Live Tiles com todos os apps do sistema, rolagem horizontal, menus rápidos e <b>sem barra lateral</b>.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/tablet-scroll.png" alt="Modo Tablet — Rolagem Horizontal" width="100%">
      <br>
      <b>Modo Tablet — Rolagem Horizontal & Sistema</b><br>
      <sub>Barra horizontal arrastável revelando Produtividade, Internet, Ferramentas e medidor de CPU/RAM ao vivo.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/start-menu-aero.png" alt="Menu Iniciar Aero com Alternância para Modo Tablet" width="100%">
      <br>
      <b>Menu Iniciar Aero com Alternância Rápida</b><br>
      <sub>Busca instantânea, atalhos em duas colunas, ações de energia e alternância em 1 clique para o <b>Modo Tablet</b>.</sub>
    </td>
  </tr>
</table>

### Aero × Aurora × Hyper

<table>
  <tr>
    <th width="33%">Aero clássico (Windows Vista)</th>
    <th width="33%">Aurora (KDE Plasma 6 / Breeze)</th>
    <th width="33%">Hyper (Googlebook OS / Material You)</th>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/screenshots/desktop-aero.png" alt="Yasmin OS no desktop Aero" width="100%">
      <sub>Vidro Aero translúcido, barra lateral de gadgets e painel de tarefas clássico.</sub>
    </td>
    <td align="center">
      <img src="docs/screenshots/aurora-desktop.png" alt="Yasmin OS no desktop Aurora" width="100%">
      <sub>Painel Breeze sem barra lateral, papel de parede Aurora Boreal, controles planos e tema escuro padrão.</sub>
    </td>
    <td align="center">
      <img src="docs/screenshots/hyper-desktop.png" alt="Yasmin OS no desktop Hyper" width="100%">
      <sub>Visual leve inspirado no Googlebook OS: barra superior minimalista, dock flutuante, widgets Material You e atalhos translúcidos.</sub>
    </td>
  </tr>
</table>

### Galeria Hyper (Googlebook OS / Material You)

Capturas reais do **Yasmin OS `v1.0.0-rc.3`** rodando no QEMU (1280×800) com a interface **Hyper** redesenhada:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/hyper-desktop.png" alt="Desktop Hyper (Googlebook OS)" width="100%">
      <br>
      <b>Desktop Hyper + Central de Boas-Vindas</b><br>
      <sub>Barra superior compacta com indicador de bateria/AC, widgets dinâmicos, atalhos em squircles obsidian, dock flutuante e banner Material You.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/hyper-drawer.png" alt="App Drawer Hyper 4x4" width="100%">
      <br>
      <b>App Drawer Hyper (Grade 4×4)</b><br>
      <sub>Fundo obsidian neutro, busca integrada, chips de categoria de alto contraste, modo de edição para fixar apps no dock e botões rápidos de energia.</sub>
    </td>
  </tr>
</table>

### Galeria Aurora (KDE Plasma / Breeze)

Capturas reais do **Yasmin OS `v1.0.0-rc.3`** rodando no QEMU (1280×800) usando a interface **Aurora**:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/oobe-aurora.png" alt="OOBE — Escolha entre Aero, Aurora e Hyper" width="100%">
      <br>
      <b>OOBE — Escolha da Interface (Aero, Aurora e Hyper)</b><br>
      <sub>Cards arredondados, barra de progresso, miniaturas ao vivo e opção de iniciar direto no <b>Modo Tablet</b>.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/oobe-hyper.png" alt="OOBE — Selecionando Hyper (Googlebook)" width="100%">
      <br>
      <b>OOBE — Modo Hyper (Googlebook OS)</b><br>
      <sub>Destaque dinâmico índigo, barra lateral com etapas concluídas e prévia em tempo real da interface selecionada.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/aurora-kickoff.png" alt="Menu Iniciar Kickoff no Aurora" width="100%">
      <br>
      <b>Menu Iniciar Kickoff</b><br>
      <sub>Busca instantânea de apps e ferramentas, duas colunas organizadas e botões de energia planos no estilo Breeze.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/aurora-dolphin.png" alt="Gerenciador de Arquivos estilo Dolphin no Aurora" width="100%">
      <br>
      <b>Explorador estilo Dolphin</b><br>
      <sub>Painel lateral <i>Locais</i> (Computador, Linux, Windows, Yasmin OS, Lixeira e D:), navegação por abas e barra de ferramentas plana.</sub>
    </td>
  </tr>
</table>

---

## Novidades da `v1.0.0-rc.3.1`

- **Overhaul Completo da Interface Hyper (Googlebook OS / Material You):**
  - **Barra Superior:** indicador de app ativo, separadores sutis, ícones vetoriais reais de **Wi-Fi** e **Volume**, bateria com terminal positivo e **raio de carga**, ponto de **Não Perturbe (DND)**, **micro-badge numérico** de notificações, hover individual no pill de status, borda inferior dinâmica, telemetria discreta de CPU/RAM no Overview e auto-hide em modo foco.
  - **Dock Flutuante:** *hover lift* de `3px`, tooltip flutuante em cápsula, **prévia em miniatura (*window peek*)**, dots multi-instância, indicador de reordenação no modo Editar, divisor equilibrado, animação elástica curta, atalho vetorial de **Lixeira**, tamanho adaptativo e auto-hide em tela cheia.
  - **App Drawer 4×4:** lupa vetorial, faixa *Sugeridos*, chips de categoria coloridos, **busca unificada** (arquivos, comandos e configurações), destaque `↵` no primeiro resultado, **menu de contexto** (*Abrir* / *Fixar* / *Informações*), **ícones vetoriais personalizados** e animação *scale-up + fade-in*.
  - **Quick Settings Material You:** tiles grandes 2×3 em cápsula com indicador ON/OFF, sliders espessos de **Brilho** (ícone de sol) e **Volume** (mudo integrado), mini player **Yasmin Mídia**, prévia de **IP/GW** no hover de Rede, seletor de energia **`Eco` (Economia Extrema) / `Balanceado` / `Performance`** e rodapé circular (*Configurações*, *Captura*, *Bloquear*, *Desligar*).
  - **Central de Notificações & Calendário:** botão `DND` no cabeçalho, `Limpar tudo`, notificações agrupadas por categoria com timestamps relativos (`agora`, `há Xm`), ações rápidas (`Abrir pasta` / `Abrir app`), card vazio elegante, **calendário mensal clicável** com dots de eventos e atalho `+ Novo lembrete...`.
  - **Widgets, Janelas & Temas:** relógio `32px` + **mostrador analógico ao vivo**, gráfico **sparkline** de CPU/RAM, barra de disco **`C:\`**, card `Notas Rápidas`, grip handle `⋮⋮` e borda `pal.accent` no hover; janelas arredondadas (`14px`) com visual *headerless* (`30px`), sombra em **2 camadas**, preview de **Snap Layouts**, dim suave em diálogos modais, **menu de contexto e Alt+Tab arredondados**, toasts em cápsula com contagem regressiva, **8 presets Material You** com dithering **Bayer 4×4**, modulação **Hora do Dia** via RTC, variante clara dedicada e modo **Alto Contraste**.
  - **Explorador Hyper:** alternador de visualização em pill, cartão `Disco C:\` na base da sidebar, linhas zebradas sutis e estado vazio ilustrado.

---

## Novidades da `v1.0.0-rc.3`

- **Interface Hyper (Googlebook OS / Material You) Redesenhada:**
  - Barra superior compacta com relógio, overview de áreas de trabalho e pill de status com ícone de bateria/AC; dock flutuante obsidian corrigido; atalhos laterais em squircles translúcidos.
  - **App Drawer 4×4** em obsidian neutro com busca, chips de categoria com alto contraste (`Todos`, `Sistema`, `Produtiv.`, `Mídia`, `Editar`) e badges `+`/`✓` visíveis apenas no modo de edição.
  - Papel de parede **Prismático** renovado, 4 temas dinâmicos Material You e banner moderno na **Central de Boas-Vindas** com o novo logo **`Y`** colorido.
- **Interface Aurora (KDE Plasma 6 / Breeze) Polida:**
  - Tema **Breeze Dark** ativado por padrão ao alternar para Aurora, papel de parede **Aurora Boreal** mais luminoso e **Menu Kickoff** com barra lateral `pal.sidebar` arredondada, badge circular inline e campo de pesquisa arredondado.
- **OOBE & Acessibilidade Atualizados:**
  - Cards e botões arredondados, barra de progresso no cabeçalho, escala de texto (`100%` / `125%` / `150%`), modo de alto contraste, resumo de inicialização e **linhas clicáveis na etapa de Revisão** para voltar e editar qualquer escolha rapidamente.
- **Segurança & Hardening do Kernel (#1–#10):**
  - Detecção de mitigações de CPU no boot (`WP`, `SMEP`, `SMAP`, `UMIP`, `NX`), `ASLR` de pilha/mmap com página de guarda, auditoria e enforcement **W^X** na `VMM`, `pledge`/`unveil` em `mkdir`/`rmdir`/`unlink`, cofre **`YVLT` v2 Encrypt-then-MAC** (`PBKDF2-HMAC-SHA256` 120k, CTR, HMAC-SHA256, `zeroize`), log de auditoria circular (`64` entradas) e importação/exportação de regras de firewall em INI.
- **SerenityOS Pack (1–11):** `SpaceAnalyzer` (com `%`), `CrashReporter` (`C:\YASMIN\CRASHES\LAST.TXT`), `ThemeEditor`, `Sobre & Ajuda` (`x86_64 • no_std`), `LaunchServer`, sandbox **`pledge()`/`unveil()`** aplicada nos syscalls Linux (`SYS_socket`, `SYS_connect`, `SYS_openat`), `SpiceAgent & SSHServer`, `CharacterMap`, `3D Viewer` (Cubo/Pirâmide/Octaedro) e `FontEditor 8×8`.
- **Puter Pack (1–10):** `KV Store` persistido em `C:\YASMIN\KV.INI`, **Dev Center** (SDK & Syscalls, `whoami`, Telemetria por App e Monitor de IA), **Registro Unificado de Apps**, **File Watcher real no FAT32**, **Cache de Miniaturas** (`preview_cache_count()` / `clear_preview_cache()`), **Serviços (`serverInfo`)**, **Drop Zone** e helpers no SDK `yasmin-user`.
- **ISO Completa All-in-One (`yasmin-os-full.iso`):** além da `yasmin-os.iso` leve, o CI gera e publica uma **ISO única com Firefox ESR embutido** (`/boot/rootfs.ext2` montado direto da memória — rode com `-m 4096M`).
- **Estabilidade, Segurança & Compatibilidade:**
  - `Desktop` alocado na heap (`Box<Desktop>`), eliminando o Ring 0 Page Fault de stack overflow no boot.
  - Hardening de `uaccess`, rollback atômico na `VMM`, preservação correta de permissões W^X (`NO_EXECUTE` apenas após carga de `.text`), `SYS_prctl(157)` real, variáveis de sandbox/software (`MOZ_DISABLE_GPU_SANDBOX=1`, `LIBGL_ALWAYS_SOFTWARE=1`), e melhorias em `ext2`, `fat32`, `tls_verify` e `socket`.
  - CI com timeout de boot estendido, diagnóstico de serial automático e testes atualizados para o novo fluxo de credenciais da tela de bloqueio.

---

## Novidades da `v1.0.0-rc.2`

- **Nova Interface Aurora (KDE Plasma / Breeze):** segunda interface gráfica completa selecionável no **OOBE** ou ao vivo em 1 clique nas **Configurações do Sistema** (**Aero ↔ Aurora**), sem barra lateral, com **painel flutuante estilo Plasma 6** (encaixe automático ao maximizar), **wallpaper exclusivo Aurora**, **Menu Iniciar Kickoff**, **KRunner (`Win+R`)**, **Explorador estilo Dolphin** (*Locais*), **Terminal Konsole** (`#232629`), **Plasma System Monitor**, **Tela de Bloqueio SDDM**, **Modo Tablet Plasma Mobile**, popups/overlays/toasts/diálogos Breeze e **4 cores de destaque** persistidas no `CONFIG.INI`.
- **SerenityOS Pack (1–11) & Puter Pack (1–10):** `SpaceAnalyzer` (com `%`), `CrashReporter` (salva em `C:\YASMIN\CRASHES\LAST.TXT`), `ThemeEditor`, `Sobre & Ajuda`, `LaunchServer`, sandbox **`pledge()`/`unveil()`** ativa nos syscalls Linux (`SYS_socket`, `SYS_connect`, `SYS_openat`), `SpiceAgent & SSHServer`, `CharacterMap`, `3D Viewer`, `FontEditor 8×8`, **`KV Store` (`C:\YASMIN\KV.INI`)**, **Dev Center**, **Telemetria por App**, **Monitor de IA**, **Registro Unificado de Apps**, **File Watcher real no FAT32**, **Cache de Miniaturas**, **Serviços (`serverInfo`)**, **Drop Zone** e helpers no SDK `yasmin-user`. Tudo acessível pela busca do Menu Iniciar / Kickoff ou `Win+R`.
- **Modo Tablet / Tela Inicial em Blocos:** nova experiência em tela cheia (sem barra lateral) com todos os aplicativos do sistema e pacotes instalados, **Live Tiles** (Relógio/Clima, Calendário, Mail, Media Player, Gerenciador de Tarefas e Área de Trabalho), barra de rolagem horizontal clicável/arrastável e menus rápidos de Bateria, Rede, Bluetooth, Áudio, Notificações e Relógio — configurável no **OOBE**, **Menu Iniciar** e **Painel de Controle**.
- **Lote 1 de Otimizações de RAM e CPU (medido em QEMU KVM, 1280×800):**
  - **Redesenhos regionais** em interações pequenas (ícones, barra de tarefas, hover e slider de volume/bateria): **−97,2% a −100%** menos `redraw_all` e até **−97,9%** menos pixels transferidos ao framebuffer.
  - **Desfoque Aero otimizado:** aritmética em ponto fixo sem divisão por pixel (`−33,9%` ciclos/pixel) e desfoque restrito às faixas visíveis de vidro em popups (`−91,6%` ciclos de blur na bandeja).
  - **Sombras com LUT pré-computada (233 B em `.rodata`):** **7× mais rápidas** (`−85,7%` ciclos) preservando resultado bit-a-bit idêntico.
  - **Gestão de memória e cache:** liberação imediata do cache de miniaturas ao fechar janelas (`−260 KB` retidos no cenário de teste), eliminação de `100%` dos `z_order.clone()` por quadro e aritmética verificada na alocação de buffers.
  - **CPU em repouso:** agrupamento por prazo no loop principal, guardas atômicas sem lock e suspensão de gadgets ociosos — **0,3% de CPU** em repouso puro (`100%` das iterações em `HLT`).
- **Visual Windows Vista Clássico + Boot Roxo Personalizado:** tela de inicialização com barra de progresso roxa (*© Programado por Pedro Gabriel Pereira da Silva*), papel de parede padrão **Windows Vista Aurora** (além da coleção **Vista Beta**), Painel de Controle com barra verde-petróleo e seleção azul-vidro Vista, Gerenciador de Arquivos com painel lateral azul-gelo e galeria de papéis de parede no estilo Vista — mantendo o som de login PCM via **Intel AC'97 DMA** e a tela de bloqueio deslizante.
- **Instalador `.deb` & ABI Linux para Firefox ESR:** validação estrita de pacotes `amd64` (arquitetura, metadados, proteção contra path traversal e detecção de scripts de manutenção) + implementação de `SYS_waitid(247)`, `SYS_shutdown(48)` e `SYS_kill(62)`.

---

## Recursos e Arquitetura

| Camada | O que o Yasmin OS implementa do zero em Rust |
| :--- | :--- |
| **Kernel & CPU** | AMD64 `no_std`, GDT/TSS/IDT, paginação isolada `CR3` por processo, escalonador preemptivo Ring 3 (100 Hz LAPIC + I/O APIC), workers SMP nos APs (escalonador Ring 3 ainda no BSP), `FXSAVE/FXRSTOR`, CSPRNG SHA-256. |
| **Compositor & UI** | Compositor próprio com vidro Aero (desfoque 2 passagens), sombras suaves, temas Claro/Escuro, **Modo Aero Tradicional** e **Modo Tablet (Tela Inicial)**, fonte TrueType Arial e 35+ apps nativos. |
| **Compatibilidade Linux** | Loader ELF64 estático e dinâmico (`PT_INTERP` / `glibc` oficial `ld-linux-x86-64.so.2` + `libc.so.6`), VFS unificado, `EXT2` streaming zero-heap, threads POSIX (`clone`), `futex`, `epoll`, `execve`, instalador `.deb` e compositor **Wayland (`wayland-0`)** com suporte experimental a **Firefox ESR**, **LibreOffice** e **NetSurf**. |
| **Compatibilidade Win32** | Loader `PE32+` (`.EXE` e `.DLL` com `.reloc` + IAT), `KERNEL32`, `USER32`, `GDI32`, `ADVAPI32` (Registro persistente) e `WS2_32` (Winsock). |
| **Rede & Segurança** | Drivers DMA Intel `e1000`/`e1000e` e `VirtIO-Net`, pilha TCP/IP própria (`Ethernet`, `ARP`, `IPv4`, `ICMP`, `UDP/DHCP`, `DNS`, `TCP`), **TLS 1.3** (`embedded-tls`), Firewall integrado e PBKDF2-HMAC-SHA256 nas senhas. |
| **Armazenamento & Áudio** | Enumeração PCI serializada com diagnóstico de BAR, comando e IRQ; allocator DMA comum com páginas alinhadas e zeradas; `SATA AHCI`, `NVMe`, `USB xHCI` (HID + Mass Storage), `FAT32` R/W com LFN, `EXT2`, `exFAT`, instalador gráfico UEFI/GPT em disco real, `Intel AC'97`, `Intel HDA` e PC Speaker. |

### Isolamento por processo e permissões

Os processos Ring 3 recebem UID/GID próprios (aplicativos usam por padrão `1000:1000`; o desktop do kernel usa `0:0`). O VFS aplica bits de leitura, escrita e execução, dono/grupo e ACLs nomeadas; os metadados ficam em `C:\YASMIN\ACL.DB`. `chmod` e `chown` usam essa tabela.

Aplicativos podem reduzir capacidades de forma irreversível pelos syscalls Yasmin: `522` (`yasmin_pledge(mask)`), `523` (`yasmin_unveil(path, perms)`) e `524` (`yasmin_acl_set(path, is_user, id, rwx_bits)`). As capacidades do `pledge` são bits 0–9: `stdio`, `rpath`, `wpath`, `cpath`, `inet`, `proc`, `gui`, `exec`, `device` e `service`. `unveil` aceita caminhos absolutos e permissões `r`, `w` e `x`; caminho vazio bloqueia novas regras. Políticas são herdadas por processos filhos.

> Para detalhes internos do kernel, memória e drivers, consulte [docs/ARQUITETURA.md](docs/ARQUITETURA.md), [docs/ROADMAP.md](docs/ROADMAP.md) e [WALKTHROUGH.md](WALKTHROUGH.md).

---

## Como Compilar e Testar

### 1. Baixar a ISO pronta (mais rápido)

Baixe `yasmin-os.iso` (ou `yasmin-os-full.iso` com Firefox ESR embutido) diretamente na página de [Releases do GitHub (`v1.0.0-rc.3`)](https://github.com/PEDRXXGAB/yasmin-os/releases/tag/v1.0.0-rc.3) e execute no QEMU:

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

### 3. Testar em PC Real (Pendrive UEFI / Legacy)

1. Grave `yasmin-os.iso` (imagem híbrida UEFI + BIOS) em um pendrive com **Rufus** (modo **DD**) ou `scripts/flash-usb.sh`.
2. Desative o **Secure Boot** na BIOS/UEFI e inicialize pelo pendrive.

### Atalhos Úteis

| Atalho | Ação |
| :--- | :--- |
| `Win` | Abre/fecha o Menu Iniciar (Modo Aero) ou alterna a Tela Inicial de Blocos (Modo Tablet) |
| `Win+E` / `Win+R` / `Win+D` | Explorador de Arquivos / Executar (`oobe`, `firefox`, `cmd`, ...) / Mostrar Área de Trabalho |
| `Alt+Tab` / `Win+Tab` | Alternador de janelas Aero / WinFlip 3D |
| `Ctrl+Shift+Esc` | Gerenciador de Tarefas |
| `Win+L` / `Win+V` / `Win+Shift+S` | Bloquear sessão / Histórico da área de transferência / Captura de área |
| `F11` | Imprime telemetria agregada de desempenho (`[PERF]`) na porta serial |

---

## Guias de Uso

### Instalação e Primeiro Início (OOBE)

O assistente abre quando a unidade do sistema ainda não tem conta configurada (ou a qualquer momento via **Win+R** → `oobe`):
- **Experimentar** inicia uma sessão temporária; **Configurar este sistema** grava conta e preferências na unidade `C:`; **Instalar** grava o sistema e o bootloader UEFI nas partições GPT/FAT32 selecionadas preservando a tabela de partições.
- Na etapa **Interface**, escolha entre **Modo Aero (tradicional)** e **Modo Tablet (Tela Inicial)** — alterável depois pelo **Menu Iniciar** ou **Painel de Controle**.
- Na etapa **Aplicativos**, marque as janelas de início automático ou informe até 8 executáveis `.ELF`/`.EXE` em `C:/LINUX` ou `C:/WINDOWS`.

### Aparência, Bateria, Wi-Fi, Bluetooth e Sons

- **Personalizar:** escolha papéis de parede das coleções Yasmin OS ou Vista Beta nos modos **Preencher**, **Ajustar** ou **Centralizar**, além de **Cor Aero automática**, modo claro/escuro, transparência e desfoque — tudo salvo no perfil do usuário.
- **Bateria e Volume no QEMU:** a bateria consulta o host via PowerShell (WSL) ou `/sys/class/power_supply` (Linux); os planos ajustam a taxa de quadros do desktop (`25` / `50` / `100` fps). No painel de volume, use arraste, setas, `Espaço` (mudo), `Enter` (mixer) e `Esc`.
- **Wi-Fi e Bluetooth no QEMU:** o painel de rede consulta redes visíveis do host (`YASMIN_WIFI=0 ./scripts/run.sh` desativa). O Bluetooth integra com o adaptador do host (BlueZ no Linux / Bluetooth Classic no Windows) com suporte a **Usar como saída** via PulseAudio/PipeWire (`pactl`).
- **Sons personalizados:** substitua os avisos colocando WAVs PCM 16-bit em `C:/YASMIN/SOUNDS` (`START.WAV`, `NOTICE.WAV`, `CONFIRM.WAV`, `WARNING.WAV`, `ALARM.WAV`, `EXIT.WAV`).

### Firefox ESR no Desktop Aero (Experimental)

Na raiz do projeto, execute `YASMIN_FIREFOX=1 ./scripts/run.sh` (usa 4 GB de RAM e `disk_firefox.img` com partição EXT2 de 512 MB). No Yasmin OS, abra pelo ícone do desktop, pelo **Modo Tablet**, ou com **Win+R** → `firefox`.
- Para reconstruir a partição EXT2 do Firefox com a VM desligada: `./scripts/build_firefox_rootfs.sh && ./scripts/prepare_firefox_disk.sh`.
- Teste de regressão IPC/perfil: `gcc -static -no-pie apps_linux/firefox_ipc_test.c -o target/ffcheck.elf`.

---

<details>
<summary><b>Histórico completo de versões e edições anteriores (v1.5 → v1.0.0-rc.1)</b></summary>

<br>

### Release Candidate 1 (`1.0.0-rc.1`)
- Versão unificada via `CARGO_PKG_VERSION`, build limpo com zero warnings, NetSurf integrado com detecção zero-copy, proteção de ESP estrangeira e preservação de `YASROOT.CFG` no OTA, e CI `ubuntu-24.04` com 17/17 testes automatizados no QEMU.

### Edições "Churros", "Bolo de Rolo", "Pé-de-Moleque", "Beijinho", "Quindim", "Pudim", "Paçoca" & "Maria-Mole"
- **`SYS_execve` real**, **`SYS_futex` real**, **`SYS_wait4`**, cache de blocos EXT2 (256 KB), overlay gravável (`/tmp`, `/home`, `/run`), leitura streaming zero-heap de arquivos gigantes (`libxul.so` ~180 MB) e primeiro boot do binário oficial `/opt/firefox/firefox`.
- Carregamento simultâneo de **64+ bibliotecas `.so` oficiais do Linux** (`libgtk-3.so.0`, `libcairo.so.2`, `libwayland-client.so.0`, `libc.so.6`, `ld-linux-x86-64.so.2`), threads POSIX (`clone(CLONE_THREAD)`), `epoll`, `eventfd2`, `timerfd`, `socketpair(AF_UNIX)`, `SCM_RIGHTS`, `memfd_create` e compositor Wayland (`xdg_toplevel`, `xdg_popup`, `wl_data_device`, `wl_pointer::set_cursor`).

### Edições "Doce de Leite", "Cocada" & "Brigadeiro"
- Caixa **Executar (`Win+R`)**, contas multi-usuário (`C:\USERS\`), Modo Não Perturbe, Relógio Mundial + Pomodoro 25m, controle de versão local `ygit`, **Yasmin Chrome Pro v2** (`BROWSER.ELF` com TLS 1.3, YouTube, busca Web, Dark Mode e AdBlock), **Yasmin News**, **Notas Autoadesivas**, **Backup & Restauração**, **Monitor de Recursos**, **Yasmin Slides**, **Agendador**, **Leitor PDF**, **Lupa 200%**, **Protetor de Tela Bolhas Aero** e apps Ring 3 (`DRAW.ELF`, `RACING.ELF`, `SOLITAIRE.ELF`, `PHOTOEDIT.ELF`, `RADIO.ELF`, `CHESS.ELF`, `DAMAS.ELF`, `MEMORIA.ELF`).

### Séries v1.5 → v9.0
- **v9.0–v8.0:** Desktop interativo com arraste livre e seleção Marquee, `/dev/fb0` + `/dev/input/event0` (`FBDOOM.ELF`, `FB0DEMO.ELF`), WEI Benchmark, `RegEdit`, `Yasmin Mail`, `Yasmin Vault` (SHA-256), `HexView`, `WINPAINT.EXE`, compactador/extrator `.ZIP`, Lixeira com `Ctrl+Z`, `SYNTH.ELF` e `BREAKOUT.ELF`.
- **v7.2–v6.0:** Abas no Explorador e Terminal (`Ctrl+T`/`Ctrl+Tab`/`Ctrl+W`), seletor de arquivos (`Ctrl+O`/`F2`), gerenciador de pacotes `ypkg`, `TELNETD.ELF`, **Yasmin Code IDE**, áreas de trabalho virtuais `[1..4]`, **Yasmin Assistant**, **Firewall**, `TETRIS.ELF`, `VELHA.ELF`, `SPACE.ELF` e Yasmin BSOD.
- **v5.0–v1.5:** `HTTPD.ELF`, `MSN.ELF`, `RAY3D.ELF`, **Yasmin Calc (`.CSV`)**, **Yasmin WordPad**, **Media Player 11**, **Disk Manager GPT**, **Yasmin Store**, **Yasmin Update OTA UEFI**, **Gerenciador de Tarefas**, `PIANO.ELF`, `CHIP8.ELF`, carregador de `.DLL`s PE32+ (`YASMINRT.DLL`), `WS2_32.DLL`, pilha TCP/IP + TLS 1.3, VFS com pipes e multitarefa preemptiva `CR3` bare-metal.

</details>

---

## Licença

Distribuído sob **GNU GPLv3** — consulte o arquivo [LICENSE](LICENSE).

# Yasmin OS "Churros"

> **Sistema operacional AMD64 independente escrito do zero em Rust — sem kernel Linux, sem Windows NT e sem Unix — edição "Churros" com `SYS_execve (59)` real substituindo a imagem ELF64 no mesmo PID, `SYS_futex (202)` com fila de espera `FUTEX_WAIT`/`FUTEX_WAKE`, `SYS_wait4 (61)` real, cache de blocos EXT2 (64×4 KB) para acelerar leitura de `.so` grandes, overlay RAMFS gravável em `/tmp`, `/home`, `/run` e `/rootfs/.*`, e compositor Wayland evoluído com `xdg_popup`, `xdg_positioner`, `wl_data_device` e `wl_pointer::set_cursor`!**

## Instalação e primeiro início

O assistente abre quando a unidade do sistema ainda não tem uma conta configurada. Para reabri-lo no desktop, pressione **Win+R** e digite `oobe`.

- **Experimentar** abre uma sessão temporária. **Configurar este sistema** grava a conta e as preferências na unidade C:. **Instalar** grava o sistema e o carregador UEFI nas partições selecionadas.
- A instalação usa duas partições GPT/FAT32 já preparadas no disco detectado, uma para o sistema e uma EFI dedicada. O assistente mostra os volumes antes de gravar e mantém a tabela de partições. O Firefox ESR e outros aplicativos de disco precisam estar presentes nos respectivos volumes para iniciar.
- O idioma muda o assistente e a preferência de idioma dos programas Linux. O relógio usa o fuso UTC fixo escolhido. Em máquina física, o relógio de hardware deve estar em UTC.
- Em **Aplicativos**, marque as janelas que devem abrir após entrar na conta. O campo **Outros** aceita até oito executáveis `.ELF` ou `.EXE` de `C:/LINUX` ou `C:/WINDOWS`, separados por vírgulas.

## Aparência Aero

Em **Personalizar**, escolha um papel de parede nas coleções Yasmin OS ou Vista Beta e use **Aplicar** para confirmar. Nas imagens da galeria, **Preencher** ocupa a tela com recorte central, **Ajustar** preserva a imagem inteira e **Centralizar** usa o tamanho nativo do arquivo incorporado. **Cor Aero automática** usa o tom dominante do fundo. Clique em uma amostra para voltar à cor manual. Essas escolhas são salvas no perfil.

## Bluetooth e sons do sistema

Inicie pelo `./scripts/run.sh` ou use `bash scripts/boot.sh ISO DISCO` para abrir imagens existentes. Depois abra o ícone Bluetooth na bandeja. Selecione o dispositivo e use **Parear**, **Conectar** ou **Usar como saída**. Se o Windows pedir confirmação ou um código, conclua esse passo na janela do próprio Windows.

A integração usa o adaptador do host. No Windows, a busca e o pareamento ativos usam Bluetooth Classic. Em Linux, a busca, o pareamento e a conexão usam BlueZ. No Windows, **Conectar** confirma conexões que o host estabelece e tenta habilitar a saída de fones compatíveis com A2DP. Perfis de outros periféricos podem exigir conexão pelo Windows.

**Usar como saída** envia o PCM do Yasmin OS à saída selecionada, sem trocar a saída padrão do computador. O Windows localiza a saída pelo contêiner do periférico. Em Linux, a escolha de uma saída Bluetooth requer PulseAudio ou PipeWire com suporte a PulseAudio e `pactl`. **Saída padrão** volta a usar a saída padrão do host. A escolha vale para a sessão da VM.

Na Central de Notificações, o **Modo silencioso** pausa balões e sons do sistema, preserva o histórico e salva a preferência no perfil. O **Testar aviso** permite ouvir o som e conferir o histórico.

Os sons originais do Yasmin OS podem ser substituídos por arquivos WAV PCM de 16 bits, mono ou estéreo, em C:/YASMIN/SOUNDS. Use START.WAV, NOTICE.WAV, CONFIRM.WAV, WARNING.WAV, ALARM.WAV e EXIT.WAV para os eventos correspondentes. O AC’97 toca até cerca de 680 ms por aviso. Sem saída PCM, o sistema usa sinais breves pelo alto-falante interno.

## Firefox ESR no desktop Aero (experimental)

Na raiz do projeto, use `YASMIN_FIREFOX=1 ./scripts/run.sh`. No Yasmin OS, pressione **Win+R** e digite `firefox`, ou pesquise **Mozilla Firefox ESR** no Iniciar. A primeira abertura no QEMU sem aceleração pode levar alguns minutos.

O modo Firefox usa 4 GB de RAM e o disco dedicado `disk_firefox.img`. A primeira preparação copia as partições EFI e FAT32 do disco padrão e inclui o Firefox ESR Linux x86-64 em português na partição EXT2 de 512 MB. Para atualizar essa partição com a VM desligada, execute `./scripts/build_firefox_rootfs.sh` e depois `./scripts/prepare_firefox_disk.sh`. O empacotador precisa das bibliotecas GTK3, Wayland e da base `shared-mime-info` no Ubuntu.

O binário oficial em `/opt/firefox/firefox-bin` roda em Ring 3 pela camada de compatibilidade Linux do kernel do Yasmin OS. O perfil em `/home/yasmin/firefox` fica em memória e é descartado ao reiniciar. A janela inicial já foi exibida no compositor Wayland. Processos de conteúdo e rede ainda podem falhar. Use apenas para testes.

O teste `apps_linux/firefox_ipc_test.c` verifica comunicação bidirecional, compartilhamento de memória após `fork()` e envio de descritores. Também confere escrita por posição, sincronização e renomeação de arquivos do perfil. Compile com `gcc -static -no-pie apps_linux/firefox_ipc_test.c -o target/ffcheck.elf` e execute o ELF dentro do Yasmin OS. O código de saída zero indica sucesso.

## Destaques da Edição "Churros" (`SYS_execve` Real + Futex + Cache EXT2 + Overlay Gravável + Wayland `xdg_popup`)

- **`SYS_execve (59)` Real no Mesmo PID:** Substitui o espaço de endereçamento (`CR3`), pilha (`argc`/`argv`/`envp`/`auxv`) e `RIP`/`RSP` de retorno via `sysretq` preservando PID e descritores abertos — validado com `CHURROS.ELF` executando `execve("/YASMIN/LINUXRL.ELF")`!
- **`SYS_futex (202)` Real + `SYS_wait4 (61)`:** Fila de espera `FUTEX_WAIT`/`FUTEX_WAKE` no kernel (checando `*uaddr == val` com `-EAGAIN` real e acordo por `(cr3, uaddr)`) e espera real por PID filho em `wait4`.
- **Cache de Blocos EXT2 (256 KB) + Overlay Gravável (`/tmp`, `/home`, `/run`, `/rootfs/.*`):** Reduz I/O repetitivo de inodes/indiretos no RootFS Linux e libera criação/escrita/remoção de arquivos temporários e perfis para GTK3 e Firefox ESR.
- **Compositor Wayland (`wayland-0`) Evoluído:** Suporte a `xdg_positioner`, `xdg_popup` (menus suspensos GTK3/Firefox), `wl_data_device`/`wl_data_source` e `wl_pointer::set_cursor`.

## Destaques da Edição "Bolo de Rolo" (EXT2 Streaming Zero-Heap + Primeiro Boot Firefox ESR!)

- **Leitura Streaming Zero-Heap no EXT2 (`OpenFileKind::Ext2File` + `ext2::read_range`):** Arquivos gigantes no RootFS Linux (como `libxul.so` de ~180 MB) são lidos sob demanda por bloco direto do SATA AHCI sem alocar buffer no heap do kernel!
- **Primeiro Boot Real do Binário Oficial `/opt/firefox/firefox` da Mozilla:** `build_firefox_rootfs.sh` baixa o Firefox ESR oficial (Linux x86_64) + todas as dependências `ldd` em uma imagem `ext2` de 512 MB; o comando `firefox` carrega `/opt/firefox/firefox` em Ring 3 via `ld-linux-x86-64.so.2`, `libpthread.so.0`, `libc.so.6` e `/proc/self/exe` real!
- **Fix Definitivo no GitHub Actions (`scripts/test_ci.py`):** Timeout ampliado + retry no teste `LINUXRL.ELF` para 17/17 `[PASS]` estável mesmo em runners sem KVM.

## Destaques da Edição "Pé-de-Moleque" (`GTK3` Oficial 64+ `.so` + Empacotador Firefox ESR!)

- **`libgtk-3.so.0` Oficial em Ring 3 (`GTK3REAL.ELF`):** Carrega **64+ bibliotecas `.so` oficiais do Linux simultaneamente** direto da partição RootFS `ext2` de 64 MB, consulta `gtk_get_major/minor/micro_version()` e executa `gdk_set_allowed_backends("wayland")` + `gtk_init_check()`!
- **Preparação Final para Firefox ESR:** `HEAP_SIZE = 64 MB`, `MAX_FDS = 64`, `GDK_BACKEND=wayland`, `MOZ_ENABLE_WAYLAND=1`, `NO_AT_BRIDGE=1` e empacotador [build_firefox_rootfs.sh](scripts/build_firefox_rootfs.sh) para gerar a imagem `ext2` de 512 MB com o Firefox ESR oficial da Mozilla!

## Destaques da Edição "Beijinho" (`Cairo + GLib + Pixman + FreeType` Oficiais em Ring 3!)

- **Pilha Gráfica Linux Real (`CAIRO.ELF`):** Um binário dinâmico real carrega ~20 bibliotecas `.so` oficiais do Ubuntu direto da partição `ext2` (`libcairo.so.2`, `libpixman-1.so.0`, `libglib-2.0.so.0`, `libfreetype.so.6`, `libfontconfig.so.1`, `libpng16.so.16`, `libz.so.1`, `libc.so.6`, `ld-linux-x86-64.so.2`) e renderiza **gráficos vetoriais anti-aliased Cairo** direto em uma janela Wayland do Desktop Aero Vista!
- **Infraestrutura Completa para GTK3 & Firefox ESR:** `/dev/shm/*` (`shm_open`), `wl_output` (`1280x800@60Hz`), `wl_data_device_manager`, `xdg_wm_base v3`, `madvise`, `prctl`, `readlink`/`readlinkat(/proc/self/exe)`, `statfs`/`fstatfs`, `getrlimit`, `sched_getaffinity`, `clock_getres` e `MAX_VFS_FILE_SIZE = 16 MB`.

## Destaques da Edição "Quindim" (`libwayland-client.so.0` Oficial em Ring 3!)

- **`libwayland-client.so.0` + `libffi.so.8` Oficiais no RootFS `ext2`:** O binário dinâmico **`WLREAL.ELF`** chama `wl_display_connect(NULL)`, `wl_display_get_fd()` e `wl_display_roundtrip()` diretamente através da biblioteca oficial `libwayland-client.so.0` do Linux, falando com o nosso compositor Wayland Aero Vista!
- **`envp` Padrão Linux na Pilha System V AMD64:** Injeta `WAYLAND_DISPLAY=wayland-0`, `XDG_RUNTIME_DIR=/run/user/0`, `HOME=/rootfs` e `LD_LIBRARY_PATH`.
- **`epoll` Real + `fcntl(F_DUPFD_CLOEXEC)` + `mmap` 256 MB:** Implementação real de `epoll_create1`/`epoll_ctl`/`epoll_wait` (`OpenFileKind::Epoll`), duplicação de FDs `F_DUPFD_CLOEXEC` e `mmap` pronto para bibliotecas gigantes (`libxul.so`).

## Destaques da Edição "Pudim" (Bibliotecas `.so` Oficiais do Linux em Ring 3!)

- **Execução Real da `glibc` Dinâmica Oficial (`ld-linux-x86-64.so.2` + `libc.so.6` + `libm.so.6`):** O binário **`DYNGLIBC.ELF`** (compilado com `gcc -O2` **dinâmico**, sem `-static`) é carregado pelo `/lib64/ld-linux-x86-64.so.2` oficial do Linux, resolve símbolos e relocações da `/lib/x86_64-linux-gnu/libc.so.6` de 2,1 MB no RootFS `ext2`, executa `malloc()`, `printf()` e `fopen("/etc/os-release")` e finaliza com `exit=0` liberando 100% das 665 páginas!
- **Evoluções de Memória & ABI Linux:** `SYS_mmap (9)` com suporte completo a `MAP_FIXED`, carregamento em chunks de até 4 MB e zeroing automático de `.bss` sobre regiões mapeadas; `SYS_pread64 (17)`; `SYS_newfstatat (262)` com `AT_EMPTY_PATH (0x1000)`; `MAX_VFS_FILE_SIZE = 4 MB` e `HEAP_SIZE = 32 MB`.

## Destaques da Edição "Paçoca" (RootFS EXT2 + Threads POSIX + Wayland Input)

- **Driver `ext2` Completo (`kernel/src/fs/ext2.rs`) + RootFS Linux GPT #3 (`LINUX_ROOTFS`):** Suporta nomes longos case-sensitive, blocos diretos/indiretos/duplamente indiretos e **symlinks reais** (`/lib64/ld-linux-x86-64.so.2 -> yld.so`, `/etc/os-release`, `/usr/share/firefox-roadmap.txt`), montado transparentemente no VFS!
- **Threads POSIX Reais (`clone(CLONE_THREAD)` compartilhando `CR3`):** Novo `sched::spawn_thread_for_current()` com controle `shared_cr3` sem double-free, permitindo múltiplas threads concorrentes na mesma memória virtual!
- **IPC Moderno Linux (Fase 3):** `eventfd2`, `timerfd_create`/`timerfd_settime`, `socketpair(AF_UNIX)`, `rt_sigaction`, `rt_sigprocmask`, `gettid`, `tgkill` — validados em Ring 3 pelo binário `glibc -static` **`PACOCAT.ELF`**!
- **Entrada Real no Compositor Wayland:** `wl_seat::get_pointer` e `wl_seat::get_keyboard` entregando `wl_pointer::motion`/`button` e `wl_keyboard::key` ao cliente Wayland!

## Destaques da Edição "Maria-Mole" (Fundação Wayland & ELF Dinâmico)

- **Mini-Compositor Wayland Real (`kernel/src/gui/wayland.rs`):** Escuta no socket UNIX `/run/user/0/wayland-0` falando o wire-protocol binário oficial (`wl_display`, `wl_registry`, `wl_compositor`, `wl_shm`, `wl_shm_pool`, `wl_buffer`, `xdg_wm_base`, `xdg_surface`, `xdg_toplevel`, `wl_seat`) e blitando buffers `XRGB8888`/`ARGB8888` direto em janelas Aero Vista!
- **Loader Dinâmico ELF64 (`PT_INTERP`):** Carrega interpretadores dinâmicos ELF em `0x4000_0000`, preenche `AT_BASE (7)` e `AT_ENTRY (9)` no vetor auxiliar `auxv` e transfere execução — validado em Ring 3 com `DYNTEST.ELF` + `/LINUX/YLD.SO`!
- **Sockets POSIX & IPC (`AF_UNIX` + `AF_INET` + `SCM_RIGHTS` + `memfd_create`):** Syscalls `poll`, `socket`, `connect`, `sendto`, `recvfrom`, `sendmsg` (com passagem de FDs `SCM_RIGHTS`), `recvmsg`, `ftruncate`, `futex`, `epoll_*` e `memfd_create` — validado com **`WLCLIENT.ELF`** (`glibc -static` falando Wayland real!) e **`POSIXNET.ELF`**!

## Destaques da Edição "Doce de Leite"

- **Caixa "Executar..." (`Win+R`) & Atalhos Globais (`Win+E`, `Win+D`):** Abra rapidamente qualquer app nativo ou `.ELF` digitando no diálogo clássico Vista (`cmd`, `regedit`, `chrome`, `racing`, `draw`, `solitaire`, `photoedit`), abra o Explorador com `Win+E` ou minimize/restaure tudo com `Win+D`.
- **Contas de Usuário & Modo "Não Perturbe":** Alterne entre perfis (`Pedro`, `Convidado`, `YasminDev`) com criação automática em `C:\USERS\` e silencie alertas sonoros com o modo Foco/Não Perturbe.
- **Relógio Mundial + Timer Pomodoro 25m:** Fusos ao vivo (**SP / NY / LON / TOK**) integrados ao Relógio Aero + botão **Pomodoro 25m**.
- **Controle de Versão Local `ygit`:** Commits locais em `C:\YASMIN\YGIT.LOG` direto do Terminal (`ygit init`, `ygit commit <msg>`, `ygit log`).
- **4 Novos Apps Ring 3:** **`DRAW.ELF`** (Yasmin Draw — fluxogramas/diagramas), **`RACING.ELF`** (Yasmin Turbo GP — corrida arcade com áudio AC'97), **`SOLITAIRE.ELF`** (Paciência Vista) e **`PHOTOEDIT.ELF`** (Editor de Fotos Pro com filtros em tempo real)!

## Destaques da Edição "Cocada" (20 Novidades)

- **Yasmin Chrome Pro v2 (`BROWSER.ELF`):** AdBlock integrado com contador na barra, barra de progresso azul durante downloads TLS 1.3 e botão **Modo Leitura**!
- **8 Novos Apps Nativos Vista (`cocada.rs`):** **Yasmin News (RSS)**, **Notas Autoadesivas (Sticky Notes -> `NOTES.INI`)**, **Central de Backup & Restauração (`BACKUP.INI`)**, **Monitor de Recursos (CPU/RAM/Disco/Rede)**, **Yasmin Slides 2007**, **Agendador de Tarefas**, **Yasmin Reader (PDF)** e **Lupa Vista 200%** + **Protetor de Tela Bolhas Aero**!
- **Novos Comandos de Shell:** **`find <termo>`** (pesquisa global em `C:\`) e **`yget <host> <path> [arquivo]`** (download HTTP direto para `C:\YASMIN\`).
- **4 Novos Apps Ring 3:** **`RADIO.ELF`** (Estúdio Lo-Fi/Synthwave AC'97), **`CHESS.ELF`** (Xadrez Aero vs IA), **`DAMAS.ELF`** (Damas Aero vs IA) e **`MEMORIA.ELF`** (Purble Pairs Vista)!

## Destaques da Edição "Brigadeiro" (Yasmin Chrome Pro)

- **Tela Cheia Responsiva Real (`SYS_WIN_SIZE = 521`):** Maximizar o **Yasmin Chrome (`BROWSER.ELF`)** redimensiona o canvas de `920×560` até `1264×724` automaticamente — preenchendo **100% da janela sem espaço branco**!
- **Acentuação UTF-8 Completa em Português:** Decodificador JSON `\u00XX` + UTF-8 + entidades HTML (`&amp;`, `&quot;`, `&#39;`) exibindo perfeitamente `ç`, `á`, `é`, `í`, `ó`, `ú`, `ã`, `õ`.
- **YouTube Ao Vivo em 2 Colunas + Página de Vídeo (`/watch?v=`):** Streaming TLS 1.3 de >1,3 MB sem duplicatas, exibindo **canal**, **duração**, chips rápidos (`Musica`, `Jogos`, `Rust OS`) e **tela de player** com título, canal, visualizações e descrição ao clicar em qualquer vídeo!
- **Busca Web Real (`DuckDuckGo HTML`), Links Clicáveis `<a href>`, Chrome Dark Mode (`Modo Escuro`), Zoom (`A-`/`A+`), Estrela de Favoritos (`*`), Histórico (`C:\YASMIN\HISTORY.INI`), Scroll do Mouse + Scrollbar, `Ctrl+C`/`Ctrl+V` na Omnibox e Inspetor de Código-Fonte (`</>`).**

## Destaques da v9.0

- **Área de Trabalho Windows Vista 100% Interativa:** Arraste ícones livremente com persistência, adicione ou remova atalhos pelo botão direito e use a **caixa de seleção azul translúcida (Marquee)** clicando e arrastando no papel de parede!
- **Linux `/dev/input/event0` + FPS 3D `FBDOOM.ELF` (`glibc -static`):** Entrada de teclado padrão Linux (`struct input_event`) somada ao `/dev/fb0` rodando um FPS 3D estilo *Doom* compilado com `gcc -O2 -static`!
- **Gerenciador de Dispositivos, Windows Calendar & Desfragmentador FAT32:** Árvore real de hardware PCI/SMP/AHCI/e1000e, calendário mensal RTC com `AGENDA.INI` e mapa visual colorido de clusters de `C:\`.
- **Win32 GDI32 Pro (`Ellipse`/`Rectangle`) + `WINPAINT.EXE`:** Novo Paint gráfico PE32+ Windows nativo rodando sobre o subsistema Win32 do Yasmin OS.
- **Yasmin SQL (`sql CREATE/INSERT/SELECT`), Mini-Lua (`lua`), Osciloscópio AC'97 (`WAVLAB.ELF`), Chat IRC (`IRC.ELF`) e Decodificador `.PNG` nativo.**

## Destaques da v8.0

- **Desktop Aero 2.0** — Passe o ponteiro sobre um aplicativo na barra de tarefas para ver uma miniatura. Janelas minimizadas mostram o último quadro. Arraste os ícones da área de trabalho para reorganizá-los. Em **Personalizar**, escolha o papel de parede e a cor das janelas e arraste os controles de transparência e desfoque. O sistema salva o tema e as posições dos ícones no perfil do usuário.

- **Subsistema Linux Gráfico (`/dev/fb0` + `FBIOGET_VSCREENINFO` + `mmap` de Arquivos):** Binários Linux reais compilados com `gcc -O2 -static` (`glibc`) podem abrir `/dev/fb0`, consultar a resolução via `ioctl`, mapear arquivos reais via `mmap()` e renderizar gráficos 32-bit em uma janela Aero (**`FB0DEMO.ELF`**)!
- **Índice de Experiência do Windows Vista (WEI Benchmark Real):** Executa benchmarks reais de CPU (`RDTSC`), RAM, Gráficos Aero 2D e Disco FAT32, atribuindo notas de **1.0 a 7.9** no card azul oficial do Vista.
- **Yasmin RegEdit (`C:\WINDOWS\REGISTRY.INI`):** Editor gráfico em árvore (`HKLM`/`HKCU`) conectado ao Registro persistente usado pelo subsistema Win32 `ADVAPI32.DLL`.
- **Yasmin Mail, Cofre SHA-256 (`Yasmin Vault`) & `HexView`:** Cliente de e-mail estilo *Windows Mail*, cofre de senhas cifrado com SHA-256 FIPS 180-4 em `C:\YASMIN\VAULT.DAT` e inspetor hexadecimal/ASCII para binários ELF64 e PE32+.
- **Compactador `.ZIP` Real (PKZIP CRC32) & Lixeira `C:\RECYCLE\`:** Geração de arquivos `.ZIP` válidos e movimentação segura para a Lixeira.
- **Yasmin Synth Studio (`SYNTH.ELF`) & Arkanoid Aero (`BREAKOUT.ELF`):** Sequenciador musical Chiptune 8×6 no Intel AC'97 DMA + jogo clássico Breakout em Ring 3.

## Arquivos e abas da v7.2

- No Explorador e no terminal, use `Ctrl+T` para criar uma aba, `Ctrl+Tab` para alternar e `Ctrl+W` para fechar. Os botões na barra de título também controlam as abas. Cada terminal guarda seu diretório, histórico e saída. Uma aba com processos ativos permanece aberta.
- Abra documentos com `Ctrl+O` e salve com `F2` no Yasmin Code, no Calc, no WordPad e no Bloco de Notas integrado. Navegue pelas pastas com o mouse, digite o nome e confirme com Enter. O seletor filtra as extensões e pede confirmação para substituir um arquivo. O Paint e o Bloco de Notas ELF usam o mesmo seletor pelos botões da janela.
- No Explorador, use o menu de contexto para copiar um arquivo e colá-lo na pasta de destino de `C:`. O rodapé mostra os bytes gravados e o total. Pressione Esc para cancelar. O nome final aparece quando termina a gravação. A aba de `D:` mostra a identificação da unidade removível detectada.
- Tema, papel de parede, volume e atalhos pessoais são lidos do perfil em `C:\USERS` ao entrar na conta. A Store continua usando seu catálogo compartilhado.

## Desktop e ferramentas da v7.1

- A Store e o terminal compartilham o registro de pacotes locais. Use `ypkg install space`, `ypkg info space` e `ypkg remove space`. Os executáveis fornecidos com o sistema continuam disponíveis no disco.
- No Yasmin Code, `Ctrl+N` cria um programa, `F2` edita o caminho de destino e `F5` executa. Use um nome FAT 8.3 como `OLA.BAS`. O editor oferece a recuperação do rascunho na próxima abertura.
- O Menu Iniciar pesquisa documentos na pasta do usuário e em `C:\YASMIN`. BASIC e batch abrem no editor, CSV no Calc, imagens no visualizador e WAV no player.
- No Explorador, envie um arquivo para a Lixeira pelo menu de contexto. `Ctrl+Z` desfaz a última exclusão. Abra a Lixeira para restaurar arquivos na pasta original, inclusive após reiniciar.
- `Win+V` abre os últimos dez textos copiados. Selecione um item com o mouse ou com as setas e Enter. `Win+Shift+S` inicia uma seleção retangular. O BMP fica em `C:\YASMIN\AAAAMMDD` com a hora e um sufixo no nome.
- No Gerenciador de Tarefas, clique na coluna CPU para ordenar os processos pela amostra mais recente. No Prompt, `hwcheck export` grava o inventário PCI e o estado dos drivers em `C:\YASMIN\HWINFO.TXT`.

## Destaques da v7.0

- **Servidor de Shell Remoto (`TELNETD.ELF` — Porta `2323`):** Conecte do seu PC via `nc localhost 2323` e execute comandos remotos (`ver`, `stats`, `clip`, `beep`) diretamente no Yasmin OS via TCP real (`SYS_TCP_ACCEPT`).
- **Yasmin Code IDE (`WindowId::CodeEditor`):** Editor com numeração de linhas, destaque colorido de sintaxe (`.BAS`/`.BAT`), `Ctrl+C`/`Ctrl+V`, salvar no FAT32 e botão **▶ Executar** com saída ao vivo no rodapé!
- **Ferramenta de Captura (`.BMP` 24-bit):** Salva captura real do framebuffer em `C:\YASMIN\CAPTURA.BMP` (640×400) com alerta na Central de Notificações.
- **Área de Transferência Global (`Clipboard` + Syscalls `518`/`519`):** Compartilhamento de texto `Ctrl+C`/`Ctrl+V` entre apps nativos e aplicativos Ring 3.
- **Relógio, Cronômetro, Alarme & Clima ao Vivo (`WindowId::ClockApp`):** Cronômetro preciso (100Hz), temporizador com alarme AC'97 e consulta de clima real (`wttr.in` via HTTP + comando `clima`).
- **Gerenciador de Pacotes `ypkg`:** Comandos `ypkg list`, `ypkg info <pkg>`, `ypkg install <pkg>` e `ypkg remove <pkg>` no Prompt `C:\>`.
- **Yasmin Starfighter (`SPACE.ELF`):** Jogo arcade 2D de nave espacial em Ring 3 com ondas de invasores, laser, pontuação e efeitos sonoros AC'97.

## Destaques da v6.0

- **Áreas de Trabalho Virtuais (`Workspaces 1 / 2 / 3 / 4`):** Seletor `[1][2][3][4]` clicável direto na Barra de Tarefas Aero para separar janelas em até 4 desktops independentes.
- **Yasmin Assistant:** Assistente local inteligente em linguagem natural que interpreta comandos como *"abrir calculadora"*, *"ver ram"*, *"ativar firewall"*, *"jogar tetris"*, *"jogar velha"* e *"modo escuro"*, com chips de ação rápida.
- **Yasmin Firewall & Monitor de Rede:** Painel com barras de tráfego `RX`/`TX` em tempo real, status das portas de servidor (`80`, `21`, `9000`) e botão real que bloqueia conexões TCP `SYN` de entrada direto na pilha `net/mod.rs`.
- **Extrator `.ZIP` Real (`miniz_oxide`):** Descompactação real de arquivos `Stored` (método 0) e `Deflate` (método 8) de pacotes `.ZIP` direto para o disco FAT32 ao clicar no Explorador de Arquivos.
- **Filtros de Imagem no Visualizador de Fotos:** Filtros de pixel em tempo real (**P&B**, **Sépia**, **Inverter**) aplicados diretamente sobre o buffer RGBA da foto aberta.
- **Jogos Clássicos Ring 3 (`TETRIS.ELF` + `VELHA.ELF`):** Tetris completo com rotação, pontuação, prévia da próxima peça e som AC'97 + Jogo da Velha gráfico contra IA.
- **Script de Inicialização (`C:\YASMIN\AUTOEXEC.BAT`) & Tela de Kernel Panic (*Yasmin BSOD*):** Execução automática de comandos no boot e tela de diagnóstico estilizada desenhada direto no framebuffer UEFI GOP em caso de falha crítica.

## Destaques da v5.0

- **Painel Web Admin (`HTTPD.ELF` v3.0):** Acesse `http://localhost:8080` ou `/api/status` (JSON) direto do navegador do seu PC para ver CPU, RAM e processos ao vivo servidos pelo kernel do Yasmin OS!
- **Yasmin Live Messenger (`MSN.ELF`):** Chat nostálgico estilo *Windows Live Messenger (Vista)* com *Chamar Atenção* (som AC'97) e escuta TCP real na porta `9000` (`nc localhost 9000`).
- **Yasmin 3D Raycaster (`RAY3D.ELF`):** Motor 3D em primeira pessoa (estilo Wolfenstein 3D) com paredes coloridas, sombreamento por distância e minimapa em tempo real em Ring 3!
- **Yasmin WordPad & Media Player 11 Vídeo:** Editor Rich Text (`# Título H1`, `**Negrito`, cores, salvar `.MD`) e modo **Vídeo / Animação Aurora** no *Yasmin Media Player 11*.
- **FTPD v2 (`PASV`/`LIST`/`STOR`), USB-Tablet Absoluto (`xHCI`), `execve`/`wait4`, SDK Rust (`sdk/yasmin-user`), `WALKTHROUGH.md` e CI Automatizado (`scripts/test_ci.py` 7/7 PASS).**

## Destaques da v4.0 (Novidades)

- **Yasmin Calc (Planilha Eletrônica `.CSV`):** Grade estilo Excel 2007 Vista com fórmulas reais (`=SOMA`, `=MEDIA`, `+`, `-`, `*`, `/`) e salvamento/abertura em `C:\YASMIN\PLANILHA.CSV` (100% compatível com Microsoft Excel).
- **Gerenciador de Discos e Partições GPT (`Disk Manager`):** Mapa visual colorido das partições GPT (`EFI_SYSTEM`, `YASMIN_OS_C`, `D:\`), status AHCI/NVMe e botão de instalação/reparo do boot UEFI.
- **Yasmin Piano Aero (`PIANO.ELF`):** Teclado musical gráfico de 1 oitava tocável por mouse ou teclas `A..K`, sintetizando notas reais no **Intel AC'97 DMA** via syscall `516`.
- **Tema Escuro Total (*Vista Obsidian Dark*):** Alternância em **Personalizar** entre modo Vista Claro e Obsidian Dark.
- **Linux ABI Real (`glibc -static` + `/proc` + `BusyBox`):** Executa binários Linux reais compilados com `gcc -O2 -static` (`LINUXRL.ELF` e `BUSYBOX.ELF` com `uname`, `echo`, `cat`, `grep`, `id`), com `/proc/cpuinfo`, `/proc/meminfo`, `/proc/uptime`, `/dev/urandom`, `IA32_FS_BASE`, `AT_RANDOM`, `mmap`, `writev` e `ioctl`.
- **Win32 Pro (`REGDEMO.EXE` + `winprobe`):** Registro do Windows persistente (`ADVAPI32.DLL` → `C:\WINDOWS\REGISTRY.INI`), `MessageBoxW`/`CreateFileW` UTF-16, `LoadLibraryA/W` + `GetProcAddress`, e analisador `winprobe <arquivo.exe>`.
- **Bandeja Completa & Boot Live ISO:** OOBE automático no boot da ISO em PC real, Bateria com planos de energia, Wi-Fi com senha + Hotspot, Bluetooth, Central de Notificações, Explorador com barra azul clicável + `CHKDSK` + leitor `.ZIP`, Browser v5 com redirects `301`/`302` + Aba Downloads, `nslookup`, `netstat` e `reboot` real de hardware.

## Destaques da v3.0 (Novidades Recentes)

- **Gerenciador de Tarefas Estilo Windows Vista (`Ctrl+Shift+Esc`):** Lista de processos Ring 3 ativos (`PID`, subsistema, RAM), gráfico histórico de CPU em tempo real, contagem de núcleos SMP e botão **Finalizar Tarefa**.
- **Yasmin Media Player 11:** Player nativo estilo WMP 11 (Vista) com equalizador colorido de 16 barras, reprodução de `.WAV` via Intel AC'97 DMA e controles de volume/mudo.
- **Yasmin Explorer v4 (`BROWSER.ELF`):** Navegador HTTP/HTTPS (TLS 1.3) com **2 Abas**, parser HTML/CSS limpo (ignora `<style>`/`<script>`, destaca `<h1>`/`<h2>` e parágrafos), extrator de links `<a href>` clicáveis, downloads e favoritos.
- **Yasmin Store, Emulador CHIP-8 & Jogos Ring 3:** Loja nativa com instalação/execução em 1 clique para **Emulador CHIP-8 (`CHIP8.ELF`)**, **Pong Win32 (`PONGWIN.EXE`)**, **Snake Aero (`SNAKE.ELF`)**, **Campo Minado (`MINAS.EXE`)**, **Yasmin Paint v2 (`PAINT.ELF` salvando `.BMP`)**, **Calculadora Win32 (`CALCWIN.EXE`)** e **Servidor HTTP Local (`HTTPD.ELF`)**.
- **Tela de Login Multi-Usuário (`Win+L`) & OOBE:** Alternância entre **Pedro (Admin)** e **Convidado** com pastas individuais em `C:\USERS\<USUARIO>`, OOBE de primeira inicialização estilo Ubuntu/Windows e Central de Boas-Vindas automática nos 5 primeiros boots.
- **Yasmin Update OTA UEFI:** Verifica commits no GitHub via HTTPS/TLS 1.3 e grava o bootloader/kernel atualizado diretamente na partição `EFI_SYSTEM` do disco.
- **Yasmin BASIC, Scripts `.BAT`/`.SH` & Diagnóstico de PC Real:** Interpretador integrado para arquivos `.BAS` (`demo.bas`, com `PRINT`, `LET`, `FOR/NEXT` e `BEEP`), scripts `.BAT`/`.SH` (`demo.bat`), comando `hwcheck` de auditoria de hardware e script [`scripts/flash-usb.sh`](scripts/flash-usb.sh) para gravar pendrive UEFI real.
- **Drivers Bare-Metal Completos:** `NVMe` SSD, `SATA AHCI`, `USB xHCI` (HID + Mass Storage `D:\`), `ext2`/`exFAT`, `Intel AC'97 DMA` + `Intel HDA` + PC Speaker, `Intel e1000/e1000e` + `VirtIO-Net`, `ImPS/2` Scroll Wheel e `ACPI S5` Poweroff.

## Destaques da Base (v1.5–v2.1)

- **Sockets Ring 3 + TLS 1.3 (`embedded-tls` `no_std`) + Navegador Gráfico (`BROWSER.ELF`) & `WS2_32.DLL`:** Syscalls de rede para aplicativos Ring 3 (`510..515`: DNS, `connect` TCP/TLS, `send`, `recv`, `close`, `ping`) e biblioteca Winsock **`WS2_32.DLL`** (`WSAStartup`, `socket`, `connect`, `send`, `recv`, `closesocket`, `htons`, `inet_addr`) para `.EXE`s Windows, comando `https` no Shell e o navegador gráfico **Yasmin Explorer (`BROWSER.ELF`)** com barra de endereços, parser HTML básico e suporte HTTP/HTTPS.

- **Instalador Gráfico Completo de Boot UEFI + Limine em SSD/HD (`SETUP.ELF` & `install`):** Grava `BOOTX64.EFI`, `YASMIN.ELF` (`yasmin-kernel`) e `limine.conf` (com LFN FAT32) diretamente na partição **`EFI_SYSTEM` (GPT #1)** além de estruturar `C:\YASMIN`, `C:\WINDOWS\SYSTEM32`, `C:\LINUX`, `C:\USERS\PEDRO` e `C:\ETC` na partição **`YASMIN_OS_C` (GPT #2)** — permitindo **boot UEFI nativo direto do SSD/HD sem pendrive ou ISO**.

- **Carregador Dinâmico de `.DLL`s & SDK `libc` (Fase 5):** Suporte real a `.DLL`s PE32+ em `C:\WINDOWS\SYSTEM32` com **Base Relocations (`.reloc` `DIR64`)**, **Export Directory**, resolução recursiva de IAT e execução de `DllMain(DLL_PROCESS_ATTACH)` (`YASMINRT.DLL` + `DLLTEST.EXE`), além do SDK `sdk/yasmin_libc.h` (`malloc`, `printf`, `fopen`/`fread`/`fwrite`/`fclose`) para apps C Linux (`SYSDEMO.ELF`).

- **Rede Real & Pilha TCP/IP (Fase 4):** Driver DMA bare-metal para placas **Intel `e1000`/`e1000e`** (`8086:100E`, `8086:10D3`) + pilha TCP/IP nativa (`Ethernet`, `ARP`, `IPv4`, `ICMP/ping`, `UDP/DHCP` automático, `DNS` e cliente `TCP/HTTP`), comandos `ipconfig`, `dhcp`, `ping` e `http`, indicador verde na bandeja e teclado **ABNT2** (com `ç`, dead keys e acentos).

- **Desktop Aero Interativo (Fase 3):** Redimensionamento suave de janelas pelas bordas e cantos, menus de contexto com botão direito estilo Windows Vista (Área de Trabalho, Explorador e Barra de Tarefas), seletor **Alt+Tab** com vidro fosco Aero, tecla **Windows** abrindo o Menu Iniciar e **Bloco de Notas (`NOTEPAD.ELF`)** rodando como processo isolado em Ring 3 conectado ao VFS.

- **VFS Completo, Pipes & Partições UEFI GPT:** Camada VFS unificando caminhos Unix (`/linux/ls.elf`, `/dev/null`) e Windows (`C:\DADOS\WIN32VFS.TXT`), tabela de File Descriptors por processo (`open`, `read`, `write`, `close`, `lseek`, `stat`, `getdents64`, `mkdir`, `unlink`, `rmdir`, `dup2`, `pipe`), passagem real de `argc`/`argv`, redirecionamento `>`/`>>`/`<`, pipelines `cmd1 | cmd2`, leitor de partições `GPT/MBR` e instalador `install`.
- **Multitarefa Preemptiva Real & Isolamento `CR3`:** Cada processo Ring 3 possui sua própria tabela de páginas `PML4` (`CR3`), pilha de kernel dedicada (64 KB), estado `FXSAVE`/`FXRSTOR` SSE2 e fatias preemptivas de 20 ms no Timer APIC (100 Hz), além de isolamento de falhas (`#PF`/`#GP` encerra apenas o processo infrator sem derrubar o SO).
- **Compositor Windows Vista Aero Multi-Janelas:** Desfoque real em 2 passagens com múltiplas janelas Ring 3 simultâneas, fonte **Arial TrueType**, janelas arrastáveis `[ — ][ □ ][ × ]`, Menu Iniciar em 2 colunas, botões dinâmicos na barra de tarefas e Vista Sidebar com **Relógio Analógico**, **Calendário** e **Medidor de CPU % + RAM + Processos Ring 3 ao vivo**.
- **Subsistema Linux (`ELF64` em Ring 3):** Executa múltiplos binários ELF64 em paralelo via `SYSCALL`/`SYSRET`. Inclui `LS.ELF`, `CAT.ELF`, `WC.ELF`, `OLA.ELF`, `CALC.ELF`, `PAINT.ELF` e `MONITOR.ELF` (Gerenciador de Tarefas gráfico ao vivo!).
- **Subsistema Windows (`PE32+ .EXE` em Ring 3):** Carrega múltiplos `.EXE` 64-bit em paralelo e resolve a **IAT** de `KERNEL32.dll`, `USER32.dll` e `GDI32.dll` (`CreateFileA`, `ReadFile`, `WriteFile`, `SetFilePointer`, `CloseHandle`, `CreateDirectoryA`, `GetCommandLineA`, `CreateWindowExA`, `GetMessageA`). Inclui `WINVFS.EXE`, `OLAWIN.EXE`, `WININFO.EXE`, `MENSAGEM.EXE` e `CALCWIN.EXE`.
- **Shell `C:\>` com Controle de Processos:** Comandos `ps` (`tasklist`), `kill <pid>` (`taskkill`), `run <app>` assíncrono com `PATH` automático (`C:\WINDOWS` e `C:\LINUX`), `dir`, `cd`, `type`, `write`, `pci` e `mem`.
- **Hardware Real (Bare-Metal):** `GDT/TSS/IDT`, `SSE2`, `ACPI RSDP/XSDT/MADT`, ativação **SMP multi-core**, `Local APIC` (100 Hz) + `I/O APIC`, `CMOS RTC` (hora/data reais), `PCI`, `PS/2`, `SATA AHCI` (Leitura e Escrita DMA 48-bit) e **`FAT32`** persistente em **`C:\`**.

## Como Compilar e Testar (Ubuntu / WSL2)

```bash
sudo apt update
sudo apt install -y build-essential git curl nasm xorriso mtools qemu-system-x86 ovmf fonts-liberation gcc-mingw-w64-x86-64
git clone https://github.com/limine-bootloader/limine.git --branch=v10.x-binary --depth=1 limine
make -C limine
./scripts/run.sh
```

### Bateria e volume no QEMU

O painel de bateria consulta a carga e a fonte de energia do computador por meio do PowerShell no WSL ou de `/sys/class/power_supply` no Linux. A consulta usa o mesmo canal local do Wi-Fi e também é desativada por `YASMIN_WIFI=0`. Os planos regulam a frequência das animações do Yasmin OS e não alteram o plano do computador.

Arraste o controle de volume ou use as setas. A barra de espaço alterna o som, Enter abre o mixer e Esc fecha o painel. O mixer controla o áudio da máquina virtual.

### Wi-Fi no QEMU

Ao abrir o menu de redes, o Yasmin OS consulta as redes visíveis no computador via Python 3 e `netsh.exe` no WSL ou `nmcli` no Linux. A lista é atualizada a cada 15 segundos enquanto o painel estiver aberto. Para desativar a consulta, use `YASMIN_WIFI=0 ./scripts/run.sh`.

A máquina virtual usa Ethernet. A integração exibe nomes, sinal e conexão ativa, sem consultar senhas. Para trocar de rede, use o sistema anfitrião. A ISO iniciada sozinha não inclui um driver Wi-Fi nativo.

## Testar em PC Real (via Rufus)
1. Grave o arquivo gerado `yasmin-os.iso` (híbrido UEFI + Legacy) em um pendrive com o **Rufus** (modo **DD**).
2. Desative o **Secure Boot** na BIOS/UEFI e dê boot pelo pendrive.

## Licença
Distribuído sob **GNU GPLv3** — veja [LICENSE](LICENSE).

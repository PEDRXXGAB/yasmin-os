# Yasmin OS `v1.0.0-rc.3` — Notas de Release & Checklist

## Principais Novidades
- **Duas Interfaces Oficiais (`Aero` + `Aurora / KDE Plasma`):**
  - Seletor lado a lado no **OOBE** (fundo dinâmico azul-ardósia e botões `#3DAEE9` ao selecionar Aurora).
  - Troca ao vivo em 1 clique nas **Configurações do Sistema** (`Trocar p/ Aero` / `Trocar p/ Aurora`).
  - **Painel flutuante Plasma 6** com sombra suave, arredondamento (`8px`) e encaixe automático ao maximizar janelas.
  - **4 cores de destaque** (Breeze Azul, Aurora Roxo, Verde Esmeralda, Laranja Sunset) propagadas em toda a interface Aurora e persistidas em `CONFIG.INI`.
  - **Wallpaper exclusivo Aurora**, **Kickoff** com logo oficial do Yasmin OS, **KRunner (`Win+R`)**, **Explorer Dolphin**, **Konsole**, **System Monitor**, **SDDM Lock Screen**, **Toasts/Diálogos/Alt+Tab Breeze** e **Modo Tablet Aurora**.
  - **10 lotes de refinamento visual** tanto no Aurora quanto no Aero (vidro mais natural, contraste ativa vs. inativa, rim DWM nos popups, sombras duplas nos rótulos).
- **SerenityOS Pack (1–11):**
  - `SpaceAnalyzer` (com `%`), `CrashReporter` (`C:\YASMIN\CRASHES\LAST.TXT`), `ThemeEditor`, `Sobre & Ajuda` (`x86_64 • no_std`), `LaunchServer`.
  - **`pledge()` e `unveil()`** aplicados nos syscalls Linux (`SYS_socket(41)`, `SYS_connect(42)`, `SYS_openat(257)`).
  - `SpiceAgent & SSHServer`, `CharacterMap`, `3D Viewer` (Cubo/Pirâmide/Octaedro com `Yaw`/`Pitch`) e `FontEditor 8×8`.
- **Puter Pack (1–10):**
  - `KV Store` persistido em `C:\YASMIN\KV.INI`, **Dev Center** (SDK & Syscalls + `whoami`), **Telemetria por App**, **Monitor de IA**.
  - **Registro Unificado de Apps**, **File Watcher real conectado ao FAT32**, **Cache de Miniaturas** (`preview_cache_bytes()`), **Serviços (`serverInfo`)**, **Drop Zone** e helpers no SDK `yasmin-user`.
- **Estabilidade & Boot:**
  - `Desktop` movido para a heap (`Box<Desktop>`), eliminando o Ring 0 Page Fault de stack overflow no boot.
  - `scripts/test_ci.py` atualizado para o novo fluxo de foco/confirmação de Convidado na tela de bloqueio + timeout de boot robusto e upload garantido de `yasmin-os-iso` no GitHub Actions.

## Checklist de Release (`v1.0.0-rc.3`)
- [x] Atualizar `version` em `kernel/Cargo.toml` para `1.0.0-rc.3`.
- [x] Capturar e revisar screenshots da interface **Aurora** (OOBE, Desktop Plasma 6, Kickoff, Dolphin).
- [x] Adicionar galeria **Aero vs Aurora** ao `README.md`.
- [x] Criar tag `v1.0.0-rc.3` (push para acionar o CI).
- [ ] Confirmar build verde no GitHub Actions (17/17 testes QEMU) e anexar `yasmin-os.iso` / `yasmin-os-full.iso` na Release.

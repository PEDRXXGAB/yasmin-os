# Catálogo de Aplicativos

O catálogo principal fica em `kernel/src/packages.rs`. O formato persistido continua baseado em `PKG.INI` e `SHA256=<id>:<hex>`; categoria e descrição são metadados do kernel.

| Categoria | Pacote | Binário | Descrição |
|---|---|---|---|
| Jogos | `tetris` | `TETRIS.ELF` | Tetris Aero Ring 3 com áudio AC'97 |
| Jogos | `velha` | `VELHA.ELF` | Jogo da velha com IA |
| Jogos | `space` | `SPACE.ELF` | Yasmin Starfighter Arcade 2D |
| Rede | `telnetd` | `TELNETD.ELF` | Servidor de shell remoto na porta 2323 |
| Rede | `httpd` | `HTTPD.ELF` | Painel web e API JSON na porta 80 |
| Rede | `ftpd` | `FTPD.ELF` | Servidor FTP PASV/LIST/STOR na porta 21 |
| Comunicação | `msn` | `MSN.ELF` | Yasmin Live Messenger na porta 9000 |
| Jogos | `ray3d` | `RAY3D.ELF` | Raycaster gráfico 3D |
| Mídia | `piano` | `PIANO.ELF` | Piano sintetizador com AC'97 |
| Ferramentas | `busybox` | `BUSYBOX.ELF` | Utilitários Linux estáticos |
| Jogos | `chip8` | `CHIP8.ELF` | Emulador CHIP-8 |
| Jogos | `pong` | `PONGWIN.EXE` | Pong compatível com Win32 |
| Jogos | `snake` | `SNAKE.ELF` | Snake Aero |
| Criatividade | `paint` | `PAINT.ELF` | Yasmin Paint |
| Internet | `browser` | `BROWSER.ELF` | Yasmin Explorer |

Gerencie os pacotes no shell com `ypkg list`, `ypkg info <pacote>`, `ypkg install <pacote>` e `ypkg remove <pacote>`.

# Passagem de trabalho para o Antigravity

## Contexto

O Codex trabalhou no Explorador de Arquivos, no Menu Power User e em recursos de janelas e multitarefa. O projeto é o Yasmin OS em Rust e fica em `C:\Users\ADMIN\.gemini\antigravity\scratch\yasmin-os`.

Confira o estado atual do repositório antes de reaplicar mudanças. Algumas alterações podem já estar no histórico compartilhado.

## Explorador de Arquivos

Foram acrescentados atalhos para copiar e colar o item selecionado, abrir o item selecionado com Enter, e navegar pela seleção com as setas. Também foi corrigido o clique no fim da barra de rolagem.

O menu de contexto passou a oferecer abrir o terminal na pasta atual, comparar a pasta aberta com a pasta anterior, destacar pastas em azul e renomear arquivos em lote. A renomeação usa nomes no formato `BATCH001`, `BATCH002` e mantém extensões suportadas. O espaço usado e livre do FAT32 é calculado ao abrir o resumo das unidades.

Arquivos envolvidos incluem `kernel/src/gui/desktop/explorer.rs`, `kernel/src/gui/desktop/files.rs`, `kernel/src/gui/desktop/overlay.rs`, `kernel/src/gui/desktop.rs` e `kernel/src/fs/fat32.rs`.

## Menu Power User

Foi adicionado Win+X e clique direito no botão Iniciar. O menu abre Apps Instalados, Gerenciador de Dispositivos, Gerenciador de Discos, Gerenciador de Tarefas, Terminal, Configurações e Executar, além de Desligar, Reiniciar, Suspender S3 e Área de Trabalho. Suspender informa quando ACPI S3 não está disponível.

Arquivos envolvidos incluem `kernel/src/drivers/keyboard.rs`, `kernel/src/gui/desktop/overlay.rs`, `kernel/src/gui/desktop.rs` e `kernel/src/main.rs`.

## Janelas e multitarefa

Foi adicionado o Snap Layouts por hover no botão Maximizar em Aero e Aurora, além do atalho Win+Z. Os layouts disponíveis incluem duas colunas 50/50, duas colunas 2/3 e 1/3, três colunas e grade 2×2.

Alt+Espaço e clique direito na barra de título abrem Restaurar, Mover, Redimensionar, Minimizar, Maximizar, Sempre no topo, mover para as áreas 1 a 4 e Fechar. As janelas podem ser movidas para uma área pelo menu. Foi adicionado Win+Ctrl+Tab para abrir a visão de áreas existente. O menu de contexto da barra inclui pastas recentes do Explorador, fixar e desafixar, nova aba para Explorador e Terminal e fechar a janela associada.

## Trabalho ainda necessário

Complete a visão de tarefas com botão para criar áreas de trabalho, renomear áreas, papel de parede independente por área e arrastar janelas entre áreas.

Complete as Jump Lists por aplicativo. O estado atual cobre pastas recentes do Explorador, mas ainda precisa de listas de arquivos recentes do Bloco de Notas, fechamento de todas as janelas da mesma aplicação e suporte consistente a nova janela e fixar/desafixar.

Revise a semântica de Terminal (Admin), pois o sistema não aparenta ter um modo separado de elevação. Confira também a renomeação em lote e a personalização das cores das pastas, que atualmente cobrem um conjunto limitado de nomes FAT32 e mantêm a cor apenas na sessão.

## Validação

`git diff --check` passou nas verificações realizadas. Não foi possível compilar neste ambiente porque `cargo` e `rustc` não estavam disponíveis. Compile e revise os fluxos de entrada no ambiente do Antigravity antes de considerar as mudanças concluídas.

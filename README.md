# Yasmin OS (v0.9)

> **Sistema operacional AMD64 independente escrito do zero em Rust — sem kernel Linux, sem Windows NT e sem Unix — com compositor estilo Windows Vista Aero ultra-otimizado (~9 MB RAM) e execução real em Ring 3 de programas Linux (`.ELF`) e Windows (`.EXE`).**

*An independent 64-bit (`x86_64`) hybrid-kernel operating system written from scratch in Rust featuring a lightweight Windows Vista Aero compositor (real 2-pass frosted glass blur, TrueType Arial font) and Ring 3 subsystems running real Linux ELF64 and Windows PE32+ (`.exe`) programs.*

## Destaques da v0.9

- **Consumo Ultra-Baixo:** Desktop gráfico completo com vidro fosco real consumindo apenas **~9 MB de RAM**.
- **Compositor Windows Vista Aero:** Desfoque real em 2 passagens, fonte **Arial TrueType**, janelas arrastáveis `[ - ] [ [] ] [ x ]`, Menu Iniciar em 2 colunas com logo espiral roxo, Vista Sidebar com **Relógio Analógico**, **Calendário** e **Medidor de CPU % + RAM ao vivo**.
- **Subsistema Linux (`ELF64` em Ring 3):** Executa binários ELF64 via `SYSCALL`/`SYSRET` (`write`, `brk`, `getpid`, `uname`, `clock_gettime`, `exit_group` + GUI). Inclui `OLA.ELF`, `CALC.ELF` e `PAINT.ELF`.
- **Subsistema Windows (`PE32+ .EXE` em Ring 3):** Carrega `.EXE` 64-bit e resolve a **IAT** de `KERNEL32.dll`, `USER32.dll` e `GDI32.dll` com trampolins Win64 de 11 bytes. Inclui `OLAWIN.EXE`, `WININFO.EXE`, `MENSAGEM.EXE` (`MessageBoxA`) e `CALCWIN.EXE` (Calculadora Gráfica!).
- **Hardware Real (Bare-Metal):** `GDT/TSS/IDT`, `SSE2`, `ACPI RSDP/XSDT/MADT`, ativação **SMP multi-core**, `Local APIC` (100 Hz) + `I/O APIC`, `CMOS RTC` (hora/data reais), `PCI`, `PS/2`, `SATA AHCI` (Leitura e Escrita DMA 48-bit) e **`FAT32`** persistente em **`C:\`**.

## Como Compilar e Testar (Ubuntu / WSL2)

```bash
sudo apt update
sudo apt install -y build-essential git curl nasm xorriso mtools qemu-system-x86 ovmf fonts-liberation gcc-mingw-w64-x86-64
git clone https://github.com/limine-bootloader/limine.git --branch=v10.x-binary --depth=1 limine
make -C limine
./scripts/run.sh
```

## Testar em PC Real (via Rufus)
1. Grave o arquivo gerado `yasmin-os.iso` (híbrido UEFI + Legacy) em um pendrive com o **Rufus** (modo **DD**).
2. Desative o **Secure Boot** na BIOS/UEFI e dê boot pelo pendrive.

## Licença
Distribuído sob **GNU GPLv3** — veja [LICENSE](LICENSE).

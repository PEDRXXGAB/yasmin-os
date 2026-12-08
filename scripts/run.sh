#!/usr/bin/env bash
set -e

echo "=== [1/4] Compilando Yasmin OS v0.9 + Apps Graficos Linux (.ELF) e Windows (.EXE) ==="
cargo build --release

gcc -O2 -ffreestanding -fno-builtin -static -nostdlib -no-pie -fno-pie -Wl,--build-id=none -Wl,-z,max-page-size=0x1000 apps_linux/ola.c -o apps_linux/ola.elf
gcc -O2 -ffreestanding -fno-builtin -static -nostdlib -no-pie -fno-pie -Wl,--build-id=none -Wl,-z,max-page-size=0x1000 apps_linux/calc.c -o apps_linux/calc.elf
gcc -O2 -ffreestanding -fno-builtin -static -nostdlib -no-pie -fno-pie -Wl,--build-id=none -Wl,-z,max-page-size=0x1000 apps_linux/paint.c -o apps_linux/paint.elf

x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/olawin.c -lkernel32 -o apps_windows/olawin.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/wininfo.c -lkernel32 -o apps_windows/wininfo.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/mensagem.c -luser32 -lkernel32 -o apps_windows/mensagem.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/calcwin.c -luser32 -lgdi32 -lkernel32 -o apps_windows/calcwin.exe

echo "=== [2/4] Montando imagem bootavel yasmin-os.iso (UEFI + Legacy) ==="
rm -rf iso_root
mkdir -p iso_root/boot/limine iso_root/EFI/BOOT

cp target/x86_64-unknown-none/release/yasmin-kernel iso_root/boot/yasmin-kernel
cp boot/limine.conf iso_root/boot/limine/
cp limine/limine-bios.sys limine/limine-bios-cd.bin limine/limine-uefi-cd.bin iso_root/boot/limine/
cp limine/BOOTX64.EFI limine/BOOTIA32.EFI iso_root/EFI/BOOT/

xorriso -as mkisofs \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    iso_root -o yasmin-os.iso

./limine/limine bios-install yasmin-os.iso

echo "=== [3/4] Atualizando disco SATA FAT32 virtual (disk_c.img) ==="
if [ ! -f disk_c.img ]; then
    dd if=/dev/zero of=disk_c.img bs=1M count=64 status=none
    mformat -i disk_c.img -F -v YASMIN_C ::
    mmd -i disk_c.img ::/YASMIN
    mmd -i disk_c.img ::/LINUX
    mmd -i disk_c.img ::/WINDOWS
    printf "Bem-vindo ao Yasmin OS v0.9!\nRode CALCWIN.EXE em C:\\WINDOWS e PAINT.ELF em C:\\LINUX!\n" > /tmp/leiame.txt
    printf "Yasmin OS 0.8\nKernel: Hibrido Rust AMD64\nSubsistemas: Linux ELF64 GUI + Windows PE64 USER32/GDI32\n" > /tmp/versao.txt
    printf "[AERO]\nTEMA=WINDOWS_VISTA\nBLUR=REAL_2PASS\nFONTE=ARIAL_TRUETYPE\n" > /tmp/config.ini
    mcopy -i disk_c.img /tmp/leiame.txt ::/LEIAME.TXT
    mcopy -i disk_c.img /tmp/versao.txt ::/VERSAO.TXT
    mcopy -i disk_c.img /tmp/config.ini ::/YASMIN/CONFIG.INI
    rm -f /tmp/leiame.txt /tmp/versao.txt /tmp/config.ini
fi

mcopy -o -i disk_c.img apps_linux/ola.elf ::/LINUX/OLA.ELF
mcopy -o -i disk_c.img apps_linux/calc.elf ::/LINUX/CALC.ELF
mcopy -o -i disk_c.img apps_linux/paint.elf ::/LINUX/PAINT.ELF
mcopy -o -i disk_c.img apps_windows/olawin.exe ::/WINDOWS/OLAWIN.EXE
mcopy -o -i disk_c.img apps_windows/wininfo.exe ::/WINDOWS/WININFO.EXE
mcopy -o -i disk_c.img apps_windows/mensagem.exe ::/WINDOWS/MENSAGEM.EXE
mcopy -o -i disk_c.img apps_windows/calcwin.exe ::/WINDOWS/CALCWIN.EXE

echo "=== [4/4] Iniciando Yasmin OS v0.9 no QEMU (UEFI + SATA AHCI + Relogio Local RTC) ==="
SATA_ARGS="-drive id=disk_c,file=disk_c.img,if=none,format=raw -device ide-hd,drive=disk_c,bus=ide.0"

if [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ] && [ -f "/usr/share/OVMF/OVMF_VARS_4M.fd" ]; then
    [ -f target/OVMF_VARS_4M.fd ] || cp /usr/share/OVMF/OVMF_VARS_4M.fd target/OVMF_VARS_4M.fd
    qemu-system-x86_64 -M q35 -smp 4 -m 512M -rtc base=localtime \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,unit=1,format=raw,file=target/OVMF_VARS_4M.fd \
        -cdrom yasmin-os.iso $SATA_ARGS -serial stdio -no-reboot -no-shutdown
else
    qemu-system-x86_64 -M q35 -smp 4 -m 512M -rtc base=localtime -cdrom yasmin-os.iso $SATA_ARGS -serial stdio -no-reboot -no-shutdown
fi

#!/usr/bin/env bash
set -e

echo "=== [1/4] Compilando Yasmin OS (AMD64 Release) ==="
cargo build --release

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

echo "=== [3/4] Preparando disco SATA FAT32 virtual (disk_c.img - 64 MB) ==="
if [ ! -f disk_c.img ]; then
    dd if=/dev/zero of=disk_c.img bs=1M count=64 status=none
    mformat -i disk_c.img -F -v YASMIN_C ::
    mmd -i disk_c.img ::/YASMIN
    mmd -i disk_c.img ::/LINUX
    mmd -i disk_c.img ::/WINDOWS
    printf "BEM-VINDO AO YASMIN OS V0.3B!\nESTE ARQUIVO FOI LIDO DO DISCO SATA AHCI EM FAT32!\nKERNEL HIBRIDO INDEPENDENTE EM RUST AMD64.\n" > /tmp/leiame.txt
    printf "YASMIN OS 0.3B\nBOOT: LIMINE UEFI/BIOS\nDRIVERS: APIC, PS/2, PCI, AHCI SATA, FAT32\n" > /tmp/versao.txt
    printf "[AEROLITE]\nTEMA=VISTA_GLASS\nOTIMIZACAO=MAXIMA\nMEMORIA_CONSUMIDA=MINIMA\n" > /tmp/config.ini
    mcopy -i disk_c.img /tmp/leiame.txt ::/LEIAME.TXT
    mcopy -i disk_c.img /tmp/versao.txt ::/VERSAO.TXT
    mcopy -i disk_c.img /tmp/config.ini ::/YASMIN/CONFIG.INI
    rm -f /tmp/leiame.txt /tmp/versao.txt /tmp/config.ini
fi

echo "=== [4/4] Iniciando Yasmin OS no QEMU (UEFI + Disco SATA AHCI) ==="
SATA_ARGS="-drive id=disk_c,file=disk_c.img,if=none,format=raw -device ide-hd,drive=disk_c,bus=ide.0"

if [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ] && [ -f "/usr/share/OVMF/OVMF_VARS_4M.fd" ]; then
    [ -f target/OVMF_VARS_4M.fd ] || cp /usr/share/OVMF/OVMF_VARS_4M.fd target/OVMF_VARS_4M.fd
    qemu-system-x86_64 -M q35 -m 512M \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,unit=1,format=raw,file=target/OVMF_VARS_4M.fd \
        -cdrom yasmin-os.iso $SATA_ARGS -serial stdio -no-reboot -no-shutdown
elif [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ]; then
    qemu-system-x86_64 -M q35 -m 512M \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -cdrom yasmin-os.iso $SATA_ARGS -serial stdio -no-reboot -no-shutdown
else
    qemu-system-x86_64 -M q35 -m 512M -cdrom yasmin-os.iso $SATA_ARGS -serial stdio -no-reboot -no-shutdown
fi

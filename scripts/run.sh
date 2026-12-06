#!/usr/bin/env bash
set -e

echo "=== [1/3] Compilando Yasmin OS (AMD64 Release) ==="
cargo build --release

echo "=== [2/3] Montando imagem bootavel yasmin-os.iso (UEFI + Legacy) ==="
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

echo "=== [3/3] Iniciando Yasmin OS no QEMU (UEFI) ==="
if [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ] && [ -f "/usr/share/OVMF/OVMF_VARS_4M.fd" ]; then
    [ -f target/OVMF_VARS_4M.fd ] || cp /usr/share/OVMF/OVMF_VARS_4M.fd target/OVMF_VARS_4M.fd
    qemu-system-x86_64 -M q35 -m 512M \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,unit=1,format=raw,file=target/OVMF_VARS_4M.fd \
        -cdrom yasmin-os.iso -serial stdio -no-reboot -no-shutdown
elif [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ]; then
    qemu-system-x86_64 -M q35 -m 512M \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -cdrom yasmin-os.iso -serial stdio -no-reboot -no-shutdown
else
    qemu-system-x86_64 -M q35 -m 512M -cdrom yasmin-os.iso -serial stdio -no-reboot -no-shutdown
fi

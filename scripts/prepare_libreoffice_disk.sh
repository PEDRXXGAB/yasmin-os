#!/usr/bin/env bash
# Cria disk_libreoffice.img com EFI + FAT32 C:\ + RootFS EXT2 (1.5 GB) para LibreOffice.
set -euo pipefail
cd "$(dirname "$0")/.."
rootfs=${1:-libreoffice_rootfs.img}
disk=disk_libreoffice.img
[[ -f "$rootfs" ]] || ./scripts/build_libreoffice_rootfs.sh "$rootfs"

base=disk_c.img
[[ -f "$base" ]] || { echo "Execute ./scripts/run.sh antes para gerar disk_c.img" >&2; exit 1; }
tmp=$(mktemp ./libreoffice-disk.XXXXXX)
trap 'rm -f -- "$tmp"' EXIT
cp --sparse=always "$base" "$tmp"
truncate -s 1640M "$tmp"
sgdisk -e -d 3 -n 3:204800:3350527 -t 3:8300 -c 3:LINUX_ROOTFS "$tmp"
dd if="$rootfs" of="$tmp" bs=1M seek=100 conv=notrunc status=none
sgdisk -v "$tmp"
mv "$tmp" "$disk"
echo "[OK] $disk pronto com LibreOffice na particao EXT2 D:\\!"

#!/usr/bin/env bash
# Cria disk_netsurf.img com EFI + FAT32 C:\ + RootFS EXT2 (128 MB) para NetSurf.
set -euo pipefail
cd "$(dirname "$0")/.."
rootfs=${1:-netsurf_rootfs.img}
disk=disk_netsurf.img
[[ -f "$rootfs" ]] || ./scripts/build_netsurf_rootfs.sh "$rootfs"

base=disk_c.img
[[ -f "$base" ]] || { echo "Execute ./scripts/run.sh antes para gerar disk_c.img" >&2; exit 1; }
tmp=$(mktemp ./netsurf-disk.XXXXXX)
trap 'rm -f -- "$tmp"' EXIT
cp --sparse=always "$base" "$tmp"
truncate -s 296M "$tmp"
sgdisk -e -d 3 -n 3:204800:598015 -t 3:8300 -c 3:LINUX_ROOTFS "$tmp"
dd if="$rootfs" of="$tmp" bs=1M seek=100 conv=notrunc status=none
sgdisk -v "$tmp"
mv "$tmp" "$disk"
echo "[OK] $disk pronto com NetSurf na particao EXT2 D:\\!"

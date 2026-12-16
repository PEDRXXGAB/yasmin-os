#!/usr/bin/env bash
# Keep the standard EFI and FAT32 partitions intact. Only replace EXT2 in a copy.
set -euo pipefail
cd "$(dirname "$0")/.."
rootfs=${1:-firefox_rootfs.img}
disk=disk_firefox.img
[[ -f "$rootfs" ]] || ./scripts/build_firefox_rootfs.sh "$rootfs"
[[ $(stat -c%s "$rootfs") == 536870912 ]]
debugfs -R "stat /opt/firefox/firefox-bin" "$rootfs" 2>/dev/null | grep -q "Type: regular"
base=disk_c.img
if [[ -e "$disk" ]]; then
    base="$disk"
    [[ $(stat -c%s "$base") == 643825664 ]]
else
    [[ $(stat -c%s "$base") == 174063616 ]]
fi
if fuser "$base" >/dev/null 2>&1; then
    echo "Disco em uso: $base" >&2
    exit 1
fi
tmp=$(mktemp ./firefox-disk.XXXXXX)
trap 'rm -f -- "$tmp"' EXIT
cp --sparse=always "$base" "$tmp"
if [[ "$base" != "$disk" ]]; then
    truncate -s 614M "$tmp"
    sgdisk -e -d 3 -n 3:204800:1253375 -t 3:8300 -c 3:LINUX_ROOTFS "$tmp"
fi
dd if="$rootfs" of="$tmp" bs=1M seek=100 conv=notrunc status=none
sgdisk -v "$tmp"
mv "$tmp" "$disk"

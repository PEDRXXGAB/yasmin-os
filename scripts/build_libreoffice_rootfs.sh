#!/usr/bin/env bash
# Empacota LibreOffice + dependencias GTK3/Wayland em uma imagem EXT2 de 1.5 GB para o Yasmin OS (Fase 02).
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-libreoffice_rootfs.img}
lo_dir="/usr/lib/libreoffice"
if [[ ! -x "$lo_dir/program/soffice.bin" ]]; then
    echo "LibreOffice nao encontrado em $lo_dir/program/soffice.bin. Instale: sudo apt install libreoffice-writer libreoffice-calc" >&2
    exit 1
fi

stage=$(mktemp -d /tmp/yasmin_lo_rootfs.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT

mkdir -p "$stage"/{bin,etc,lib/x86_64-linux-gnu,lib64,usr/lib/x86_64-linux-gnu,usr/lib/libreoffice,usr/share/fonts,tmp,home/yasmin}
cp -a "$lo_dir/." "$stage/usr/lib/libreoffice/"
cp -L /lib64/ld-linux-x86-64.so.2 "$stage/lib64/"

copy_deps() {
    local bin="$1"
    ldd "$bin" 2>/dev/null | awk '/=> \// {print $3}' | while read -r lib; do
        [[ -f "$lib" ]] || continue
        local rel="${lib#/}"
        mkdir -p "$stage/$(dirname "$rel")"
        [[ -e "$stage/$rel" ]] || cp -L "$lib" "$stage/$rel" 2>/dev/null || true
    done
}

copy_deps "$lo_dir/program/soffice.bin"
for so in "$lo_dir/program/"*.so; do
    [[ -f "$so" ]] && copy_deps "$so"
done

[[ -d /usr/share/fonts/truetype ]] && cp -a /usr/share/fonts/truetype "$stage/usr/share/fonts/" || true
truncate -s 1536M "$out"
mke2fs -q -t ext2 -b 4096 -L LIBREOFFICE_ROOTFS -d "$stage" "$out"
echo "[OK] $out criado (1.5 GB EXT2 com LibreOffice + deps)!"

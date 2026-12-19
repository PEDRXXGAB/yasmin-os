#!/usr/bin/env bash
# Empacota NetSurf (GTK3 ou Framebuffer) + libs + certificados SSL em imagem EXT2 de 128 MB para o Yasmin OS.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-netsurf_rootfs.img}
ns_bin=$(command -v netsurf-gtk || command -v netsurf-fb || command -v netsurf || true)
if [[ -z "$ns_bin" ]]; then
    echo "NetSurf nao encontrado. Instale no Ubuntu/WSL: sudo apt install netsurf-gtk" >&2
    exit 1
fi
ns_real=$(readlink -f "$ns_bin")

stage=$(mktemp -d /tmp/yasmin_ns_rootfs.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT

mkdir -p "$stage"/{bin,etc/ssl/certs,lib/x86_64-linux-gnu,lib64,usr/bin,usr/lib/x86_64-linux-gnu,usr/share/netsurf,usr/share/fonts,tmp,home/yasmin}
cp -L "$ns_real" "$stage/usr/bin/netsurf-gtk"
chmod +x "$stage/usr/bin/netsurf-gtk"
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
copy_deps "$ns_real"

[[ -d /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0 ]] && {
    cp -a /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0 "$stage/usr/lib/x86_64-linux-gnu/"
    find /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0 -name '*.so' | while read -r so; do
        copy_deps "$so"
    done
} || true
[[ -d /usr/share/mime ]] && cp -a /usr/share/mime "$stage/usr/share/" || true
[[ -d /usr/share/icons/hicolor ]] && { mkdir -p "$stage/usr/share/icons"; cp -a /usr/share/icons/hicolor "$stage/usr/share/icons/"; } || true
[[ -d /usr/share/icons/Adwaita ]] && { mkdir -p "$stage/usr/share/icons"; cp -a /usr/share/icons/Adwaita "$stage/usr/share/icons/"; } || true
[[ -d /usr/share/netsurf ]] && cp -a /usr/share/netsurf/. "$stage/usr/share/netsurf/" || true
[[ -d /usr/share/fonts/truetype ]] && cp -a /usr/share/fonts/truetype "$stage/usr/share/fonts/" || true
[[ -d /usr/share/X11/xkb ]] && { mkdir -p "$stage/usr/share/X11/xkb"; cp -rL /usr/share/X11/xkb/. "$stage/usr/share/X11/xkb/"; } || true
[[ -d /etc/fonts ]] && cp -a /etc/fonts "$stage/etc/" || true
[[ -d /usr/share/glib-2.0/schemas ]] && { mkdir -p "$stage/usr/share/glib-2.0"; cp -a /usr/share/glib-2.0/schemas "$stage/usr/share/glib-2.0/"; } || true
[[ -f /etc/ssl/certs/ca-certificates.crt ]] && cp -L /etc/ssl/certs/ca-certificates.crt "$stage/etc/ssl/certs/" || true

printf 'nameserver 10.0.2.3\n' > "$stage/etc/resolv.conf"
printf '127.0.0.1 localhost\n' > "$stage/etc/hosts"
printf 'hosts: files dns\n' > "$stage/etc/nsswitch.conf"

truncate -s 128M "$out"
mke2fs -q -t ext2 -b 4096 -L NETSURF_ROOTFS -d "$stage" "$out"
echo "[OK] $out criado (128 MB EXT2 com NetSurf + SSL + deps)!"

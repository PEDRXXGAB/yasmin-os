#!/usr/bin/env bash
# Empacotador do RootFS EXT2 dedicado para testar o Firefox ESR oficial (Linux x86_64 --wayland) no Yasmin OS!
set -e

OUT_IMG="${1:-firefox_rootfs.img}"
STAGE="/tmp/yasmin_firefox_rootfs"
FF_URL="https://download.mozilla.org/?product=firefox-esr-latest&os=linux64&lang=pt-BR"

echo "=== [1/3] Preparando arvore RootFS Linux (glibc + Wayland + GTK3 + NSS) ==="
rm -rf "$STAGE"
mkdir -p "$STAGE"/{etc,lib64,lib/x86_64-linux-gnu,usr/lib/x86_64-linux-gnu,usr/bin,opt,run/user/0,tmp}
printf "NAME=\"Yasmin OS Firefox ESR RootFS\"\nID=yasmin-linux\n" > "$STAGE/etc/os-release"

cp -L /lib64/ld-linux-x86-64.so.2 "$STAGE/lib64/ld-linux-x86-64.so.2"
for lib in /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 /usr/lib/x86_64-linux-gnu/libwayland-client.so.0; do
    if [ -f "$lib" ]; then
        cp -L "$lib" "$STAGE/lib/x86_64-linux-gnu/$(basename "$lib")"
        for dep in $(ldd "$lib" | awk '/=> \//{print $3}'); do
            b=$(basename "$dep")
            [ ! -f "$STAGE/lib/x86_64-linux-gnu/$b" ] && cp -L "$dep" "$STAGE/lib/x86_64-linux-gnu/$b"
            ln -sf "/lib/x86_64-linux-gnu/$b" "$STAGE/usr/lib/x86_64-linux-gnu/$b"
        done
    fi
done

echo "=== [2/3] Baixando Firefox ESR oficial (Linux x86_64) da Mozilla ==="
curl -L "$FF_URL" -o /tmp/firefox-esr.tar.xz
tar -xf /tmp/firefox-esr.tar.xz -C "$STAGE/opt/"
rm -f /tmp/firefox-esr.tar.xz

echo "=== [3/3] Gerando imagem EXT2 ($OUT_IMG, 512 MB) ==="
/sbin/mke2fs -q -t ext2 -b 4096 -L FIREFOX_ROOTFS -d "$STAGE" "$OUT_IMG" 512M
rm -rf "$STAGE"
echo "=== [OK] $OUT_IMG pronta! Anexe como particao EXT2 ou disco SATA para testar /opt/firefox/firefox ==="

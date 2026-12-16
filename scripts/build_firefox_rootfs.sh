#!/usr/bin/env bash
# Empacotador do RootFS EXT2 dedicado para testar o Firefox ESR oficial (Linux x86_64 --wayland) no Yasmin OS!
set -e

OUT_IMG="${1:-firefox_rootfs.img}"
STAGE=$(mktemp -d)
trap 'rm -rf -- "$STAGE"' EXIT
FF_URL="https://download.mozilla.org/?product=firefox-esr-latest&os=linux64&lang=pt-BR"

echo "=== [1/3] Preparando arvore RootFS Linux (glibc + Wayland + GTK3 + NSS) ==="
mkdir -p "$STAGE"/{etc,lib64,lib/x86_64-linux-gnu,usr/lib/x86_64-linux-gnu,usr/bin,opt,run/user/0,tmp}
printf "NAME=\"Yasmin OS Firefox ESR RootFS\"\nID=yasmin-linux\n" > "$STAGE/etc/os-release"
printf "1234567890abcdef1234567890abcdef\n" > "$STAGE/etc/machine-id"
if [ -d /usr/share/X11/xkb ]; then
    mkdir -p "$STAGE/usr/share/X11"
    cp -rL /usr/share/X11/xkb "$STAGE/usr/share/X11/xkb"
fi

cp -L /lib64/ld-linux-x86-64.so.2 "$STAGE/lib64/ld-linux-x86-64.so.2"
for extra in libpthread.so.0 libdl.so.2 librt.so.1 libstdc++.so.6 libgcc_s.so.1 libm.so.6 libc.so.6; do
    p="/usr/lib/x86_64-linux-gnu/$extra"
    [ ! -f "$p" ] && p="/lib/x86_64-linux-gnu/$extra"
    if [ -f "$p" ]; then
        cp -L "$p" "$STAGE/lib/x86_64-linux-gnu/$extra"
        ln -sf "/lib/x86_64-linux-gnu/$extra" "$STAGE/usr/lib/x86_64-linux-gnu/$extra"
    fi
done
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
curl -fLsS --retry 2 "$FF_URL" -o "$STAGE/firefox-esr.tar.xz"
tar -xf "$STAGE/firefox-esr.tar.xz" -C "$STAGE/opt/"
rm "$STAGE/firefox-esr.tar.xz"
mkdir -p "$STAGE/etc/fonts" "$STAGE/usr/share/fonts" "$STAGE/usr/share/icons/default"
printf '%s\n' '<fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fontconfig</cachedir></fontconfig>' > "$STAGE/etc/fonts/fonts.conf"
cp kernel/assets/arial{,_bold}.ttf "$STAGE/usr/share/fonts/"
if [ -d /usr/share/icons/Adwaita/cursors ]; then
    cp -rL /usr/share/icons/Adwaita/cursors "$STAGE/usr/share/icons/default/"
fi
for bin in "$STAGE/opt/firefox/firefox" "$STAGE/opt/firefox/libxul.so"; do
    for dep in $(ldd "$bin" 2>/dev/null | awk '/=> \//{print $3}'); do
        b=$(basename "$dep")
        if [ -f "$dep" ] && [ ! -f "$STAGE/lib/x86_64-linux-gnu/$b" ]; then
            cp -L "$dep" "$STAGE/lib/x86_64-linux-gnu/$b"
            ln -sf "/lib/x86_64-linux-gnu/$b" "$STAGE/usr/lib/x86_64-linux-gnu/$b"
        fi
    done
done

echo "=== [3/3] Gerando imagem EXT2 ($OUT_IMG, 512 MB) ==="
/sbin/mke2fs -q -t ext2 -b 4096 -L FIREFOX_ROOTFS -d "$STAGE" "$OUT_IMG" 512M
echo "=== [OK] $OUT_IMG pronta! Anexe como particao EXT2 ou disco SATA para testar /opt/firefox/firefox ==="

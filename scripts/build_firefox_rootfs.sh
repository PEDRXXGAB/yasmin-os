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
# GIO uses the MIME database to select the decoder for GTK resource icons.
mkdir -p "$STAGE/usr/share/mime"
cp /usr/share/mime/{mime.cache,aliases,globs,globs2,magic,subclasses,types} "$STAGE/usr/share/mime/"
for bin in "$STAGE/opt/firefox/firefox" "$STAGE/opt/firefox/libxul.so"; do
    for dep in $(ldd "$bin" 2>/dev/null | awk '/=> \//{print $3}'); do
        b=$(basename "$dep")
        if [ -f "$dep" ] && [ ! -f "$STAGE/lib/x86_64-linux-gnu/$b" ]; then
            cp -L "$dep" "$STAGE/lib/x86_64-linux-gnu/$b"
            ln -sf "/lib/x86_64-linux-gnu/$b" "$STAGE/usr/lib/x86_64-linux-gnu/$b"
        fi
    done
done

# Some GTK installations delegate PNG decoding to external glycin helpers.
# Use the Debian 13 build with a built-in PNG decoder in that case.
libdir="$STAGE/lib/x86_64-linux-gnu"
if readelf -d "$libdir/libgdk_pixbuf-2.0.so.0" | grep -q libglycin; then
    packages=$(mktemp -d)
    trap 'rm -rf -- "$STAGE" "$packages"' EXIT
    fetch_decoder() {
        local url=$1 checksum=$2 lib=$3
        curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/$url" -o "$packages/pkg.deb"
        printf '%s  %s\n' "$checksum" "$packages/pkg.deb" | sha256sum -c -
        dpkg-deb -x "$packages/pkg.deb" "$packages/root"
        cp -L "$packages/root/usr/lib/x86_64-linux-gnu/$lib" "$libdir/"
    }
    fetch_decoder g/gdk-pixbuf/libgdk-pixbuf-2.0-0_2.42.12+dfsg-4+deb13u1_amd64.deb 94150fb955b2d3a9a5e054e31c5a4b048bad4a479207e86cde46fbc975c838b4 libgdk_pixbuf-2.0.so.0
    fetch_decoder libj/libjpeg-turbo/libjpeg62-turbo_2.1.5-4_amd64.deb 5504299ad0e3c0a9ca9f962a68a650a040db52f9f416a109e74df48d55601d3f libjpeg.so.62
    mkdir -p "$STAGE/usr/share/doc"
    cp -r "$packages/root/usr/share/doc/." "$STAGE/usr/share/doc/"
fi

echo "=== [3/3] Gerando imagem EXT2 ($OUT_IMG, 512 MB) ==="
/sbin/mke2fs -q -t ext2 -b 4096 -L FIREFOX_ROOTFS -d "$STAGE" "$OUT_IMG" 512M
echo "=== [OK] $OUT_IMG pronta! Anexe como particao EXT2 ou disco SATA para testar /opt/firefox/firefox ==="

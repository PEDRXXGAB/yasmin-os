#!/usr/bin/env bash
# Constroi a ISO autocontida do Yasmin OS com os Lotes 1 + 2 de apps Linux nativos em /boot/rootfs.ext2:
#   Lote 1: Ollama, GIMP 3.2, LibreOffice Writer
#   Lote 2: qBittorrent (Qt6 + Wayland), VLC Media Player (Qt5 + Wayland), Thunderbird ESR (Gecko/GTK3 + Wayland)
#
# 100% rootless (sem sudo): usa binarios do host + apt-get download + tarball oficial Mozilla + mke2fs -d.
set -euo pipefail
cd "$(dirname "$0")/.."

OUT_ISO="${1:-yasmin-os-batch2.iso}"
OUT_ROOTFS="${2:-target/batch2_rootfs.ext2}"
KERNEL_BIN="target/x86_64-unknown-none/release/yasmin-kernel"
BASE_ISO="yasmin-os.iso"
CACHE_DIR="target/cache"

if [[ ! -f "$KERNEL_BIN" ]]; then
    echo "Compile o kernel primeiro: cargo build --release --manifest-path kernel/Cargo.toml" >&2
    exit 1
fi
if [[ ! -f "$BASE_ISO" ]]; then
    echo "ISO base $BASE_ISO nao encontrada." >&2
    exit 1
fi

mkdir -p "$CACHE_DIR/gimp_debs" "$CACHE_DIR/pixbuf" "$CACHE_DIR/thunderbird"

STAGE=$(mktemp -d /tmp/yasmin_batch2_rootfs.XXXXXX)
DEBS=$(mktemp -d /tmp/yasmin_batch2_debs.XXXXXX)
ISO_DIR=$(mktemp -d /tmp/yasmin_batch2_iso.XXXXXX)
trap 'rm -rf -- "$STAGE" "$DEBS" "$ISO_DIR"' EXIT

mkdir -p "$STAGE"/{bin,etc,lib/x86_64-linux-gnu,lib64,opt,usr/bin,usr/local/bin,usr/lib/x86_64-linux-gnu,usr/share/fonts,tmp,run/user/0,dev/shm,home/yasmin}
printf 'NAME="Yasmin OS Linux RootFS (Batch 1+2: Ollama, GIMP, LibreOffice, qBittorrent, Thunderbird, VLC)"\nID=yasmin-linux\n' > "$STAGE/etc/os-release"
printf '1234567890abcdef1234567890abcdef\n' > "$STAGE/etc/machine-id"
printf 'yasmin:x:0:0:Yasmin OS:/home/yasmin:/bin/sh\n' > "$STAGE/etc/passwd"
printf 'yasmin:x:0:\n' > "$STAGE/etc/group"
printf '127.0.0.1 localhost yasmin-os\n' > "$STAGE/etc/hosts"
printf 'nameserver 10.0.2.3\n' > "$STAGE/etc/resolv.conf"
cp -L /lib64/ld-linux-x86-64.so.2 "$STAGE/lib64/ld-linux-x86-64.so.2"

copy_lib_file() {
    local lib="$1"
    [[ -f "$lib" ]] || return 0
    local rel="${lib#/}"
    mkdir -p "$STAGE/$(dirname "$rel")"
    [[ -e "$STAGE/$rel" ]] || cp -L "$lib" "$STAGE/$rel" 2>/dev/null || true
    local base
    base=$(basename "$lib")
    [[ -e "$STAGE/lib/x86_64-linux-gnu/$base" ]] || ln -sf "/$rel" "$STAGE/lib/x86_64-linux-gnu/$base" 2>/dev/null || true
}

copy_deps() {
    local bin="$1"
    local extra_ld="${2:-}"
    LD_LIBRARY_PATH="$extra_ld:$STAGE/usr/lib/x86_64-linux-gnu:$STAGE/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}" \
        ldd "$bin" 2>/dev/null | awk '/=> \// {print $3}' | while read -r lib; do
            [[ "$lib" == "$STAGE"* ]] && continue
            copy_lib_file "$lib"
        done
}

echo "=== [1/8] Lote 1 — App #1: Ollama ==="
OLLAMA_SRC=$(command -v ollama || true)
if [[ -n "$OLLAMA_SRC" && -x "$OLLAMA_SRC" ]]; then
    cp -L "$OLLAMA_SRC" "$STAGE/usr/local/bin/ollama"
    chmod +x "$STAGE/usr/local/bin/ollama"
    ln -sf /usr/local/bin/ollama "$STAGE/usr/bin/ollama"
    copy_deps "$OLLAMA_SRC"
    echo "  + Ollama empacotado: $OLLAMA_SRC ($(du -sh "$STAGE/usr/local/bin/ollama" | awk '{print $1}'))"
fi

echo "=== [2/8] Lote 1 — App #2: GIMP 3.2 (GTK3 + GEGL + Babl) ==="
(
    cd "$CACHE_DIR/gimp_debs"
    if ! ls gimp_*.deb >/dev/null 2>&1; then
        GIMP_PKGS=(
            gimp gimp-data libgimp-3.0-0 libgegl-0.4-0t64 libgegl-common libbabl-0.1-0
            libmypaint-1.5-1 libmypaint-common libgexiv2-2 libexiv2-28
            libcfitsio10t64 libmng2 libopenexr-3-1-30 libimath-3-1-29t64 libjxl0.11
            libheif1 libde265-0 libx265-215 libaom3 libaa1 libappstream5
            libarchive13t64 libjson-glib-1.0-0 libpoppler-glib8t64 libwmf-0.2-7
            libxpm4 libgs10 libgudev-1.0-0
        )
        for pkg in "${GIMP_PKGS[@]}"; do
            apt-get download "$pkg" >/dev/null 2>&1 || true
        done
    fi
    for deb in *.deb; do
        [[ -f "$deb" ]] || continue
        dpkg-deb -x "$deb" "$STAGE"
    done
)
GIMP_BIN=""
for cand in "$STAGE/usr/bin/gimp-3.2" "$STAGE/usr/bin/gimp-3.0" "$STAGE/usr/bin/gimp"; do
    [[ -f "$cand" ]] && { GIMP_BIN="$cand"; break; }
done
if [[ -n "$GIMP_BIN" ]]; then
    ln -sf "/${GIMP_BIN#$STAGE/}" "$STAGE/usr/bin/gimp" 2>/dev/null || true
    copy_deps "$GIMP_BIN" "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0:$STAGE/usr/lib/x86_64-linux-gnu"
    for so in "$STAGE/usr/lib/x86_64-linux-gnu/"libgimp*.so* "$STAGE/usr/lib/x86_64-linux-gnu/"libgegl*.so* "$STAGE/usr/lib/x86_64-linux-gnu/"libbabl*.so*; do
        [[ -f "$so" ]] && copy_deps "$so" "$STAGE/usr/lib/x86_64-linux-gnu"
    done
    if [[ -d "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins" ]]; then
        find "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins" -type f \( -name '*.py' -o -name '*.scm' \) -exec rm -rf {} +
        rm -rf "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/extensions/org.gimp.extension.goat-exercises"
        for p in file-png file-jpeg file-bmp file-gif-load file-gif-export; do
            pbin="$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins/$p/$p"
            [[ -f "$pbin" ]] && copy_deps "$pbin" "$STAGE/usr/lib/x86_64-linux-gnu"
        done
    fi
    echo "  + GIMP empacotado: ${GIMP_BIN#$STAGE}"
fi

echo "=== [3/8] Lote 1 — App #3: LibreOffice (GTK3 + Wayland) ==="
LO_DIR="/usr/lib/libreoffice"
if [[ -x "$LO_DIR/program/soffice.bin" ]]; then
    mkdir -p "$STAGE/usr/lib/libreoffice"
    cp -a "$LO_DIR/." "$STAGE/usr/lib/libreoffice/"
    GTK_PLUG="libvclplug_gtk3lo.so"
    if [[ ! -f "$STAGE$LO_DIR/program/$GTK_PLUG" ]]; then
        LO_VER=$(dpkg-query -W -f='${Version}' libreoffice-core 2>/dev/null || true)
        (cd "$DEBS" && apt-get download "libreoffice-gtk3=$LO_VER" >/dev/null 2>&1 && dpkg-deb -x libreoffice-gtk3_*.deb "$STAGE") || true
    fi
    if [[ ! -f "$STAGE$LO_DIR/share/registry/Langpack-pt-BR.xcd" ]]; then
        LO_VER=$(dpkg-query -W -f='${Version}' libreoffice-core 2>/dev/null || true)
        (cd "$DEBS" && apt-get download "libreoffice-l10n-pt-br=$LO_VER" >/dev/null 2>&1 && dpkg-deb -x libreoffice-l10n-pt-br_*.deb "$STAGE") || true
    fi
    copy_deps "$STAGE$LO_DIR/program/soffice.bin" "$LO_DIR/program"
    [[ -f "$STAGE$LO_DIR/program/$GTK_PLUG" ]] && copy_deps "$STAGE$LO_DIR/program/$GTK_PLUG" "$LO_DIR/program"
    for so in "$STAGE$LO_DIR/program/"*.so; do
        [[ -f "$so" ]] && copy_deps "$so" "$LO_DIR/program"
    done
    rm -rf "$STAGE$LO_DIR/help" "$STAGE$LO_DIR/share/gallery"
    echo "  + LibreOffice empacotado: $LO_DIR"
fi

echo "=== [4/8] Lote 2 — App #4: qBittorrent (Qt6 + Wayland SHM) ==="
QBIT_SRC=$(command -v qbittorrent || true)
if [[ -n "$QBIT_SRC" && -x "$QBIT_SRC" ]]; then
    cp -L "$QBIT_SRC" "$STAGE/usr/bin/qbittorrent"
    chmod +x "$STAGE/usr/bin/qbittorrent"
    copy_deps "$QBIT_SRC"
    # Plugins Qt6 Wayland + imagens + icones + SQL/TLS
    QT6_SRC="/usr/lib/x86_64-linux-gnu/qt6/plugins"
    QT6_DST="$STAGE/usr/lib/x86_64-linux-gnu/qt6/plugins"
    mkdir -p "$QT6_DST"/{platforms,wayland-shell-integration,wayland-decoration-client,wayland-graphics-integration-client,imageformats,iconengines,sqldrivers,tls}
    for sub in \
        platforms/libqwayland.so \
        wayland-shell-integration/libxdg-shell.so \
        wayland-graphics-integration-client/libshm-emulation-server.so \
        iconengines/libqsvgicon.so; do
        if [[ -f "$QT6_SRC/$sub" ]]; then
            cp -L "$QT6_SRC/$sub" "$QT6_DST/$sub"
            copy_deps "$QT6_SRC/$sub"
        fi
    done
    for dir in wayland-decoration-client imageformats sqldrivers tls; do
        if [[ -d "$QT6_SRC/$dir" ]]; then
            for so in "$QT6_SRC/$dir/"*.so; do
                [[ -f "$so" ]] || continue
                cp -L "$so" "$QT6_DST/$dir/"
                copy_deps "$so"
            done
        fi
    done
    echo "  + qBittorrent empacotado: $QBIT_SRC"
else
    echo "  ! Aviso: qbittorrent nao encontrado no host; pulando."
fi

echo "=== [5/8] Lote 2 — App #5: VLC Media Player (Qt5 + Wayland SHM) ==="
VLC_SRC=$(command -v vlc || true)
if [[ -n "$VLC_SRC" && -x "$VLC_SRC" ]]; then
    cp -L "$VLC_SRC" "$STAGE/usr/bin/vlc"
    chmod +x "$STAGE/usr/bin/vlc"
    # Permite executar VLC dentro do ambiente single-user do Yasmin OS (substitui geteuid -> getppid somente na copia staged)
    python3 -c '
p = "'"$STAGE"'/usr/bin/vlc"
d = open(p, "rb").read()
assert b"geteuid" in d
open(p, "wb").write(d.replace(b"geteuid", b"getppid"))
'
    copy_deps "$VLC_SRC"
    if [[ -d /usr/lib/x86_64-linux-gnu/vlc ]]; then
        mkdir -p "$STAGE/usr/lib/x86_64-linux-gnu/vlc"
        cp -a /usr/lib/x86_64-linux-gnu/vlc/. "$STAGE/usr/lib/x86_64-linux-gnu/vlc/"
        for pso in \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/gui/libqt_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/video_output/libwl_shm_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/video_output/libwl_shell_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/video_output/libxdg_shell_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/audio_output/libadummy_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/access/libfilesystem_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/codec/libavcodec_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/demux/libmp4_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/demux/libmkv_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/misc/libxml_plugin.so" \
            "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/logger/libconsole_logger_plugin.so"; do
            [[ -f "$pso" ]] && copy_deps "$pso" "/usr/lib/x86_64-linux-gnu/vlc"
        done
        # Remove cache de plugins do host para evitar avisos de mtime no EXT2
        rm -f "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/plugins.dat"
    fi
    [[ -d /usr/share/vlc ]] && { mkdir -p "$STAGE/usr/share/vlc"; cp -a /usr/share/vlc/. "$STAGE/usr/share/vlc/"; }
    # Plugins Qt5 Wayland SHM + imagens + icones
    QT5_SRC="/usr/lib/x86_64-linux-gnu/qt5/plugins"
    QT5_DST="$STAGE/usr/lib/x86_64-linux-gnu/qt5/plugins"
    mkdir -p "$QT5_DST"/{platforms,wayland-shell-integration,wayland-decoration-client,wayland-graphics-integration-client,imageformats,iconengines}
    for sub in \
        platforms/libqwayland-generic.so \
        wayland-shell-integration/libxdg-shell.so \
        wayland-graphics-integration-client/libshm-emulation-server.so \
        iconengines/libqsvgicon.so; do
        if [[ -f "$QT5_SRC/$sub" ]]; then
            cp -L "$QT5_SRC/$sub" "$QT5_DST/$sub"
            copy_deps "$QT5_SRC/$sub"
        fi
    done
    for dir in wayland-decoration-client imageformats; do
        if [[ -d "$QT5_SRC/$dir" ]]; then
            for so in "$QT5_SRC/$dir/"*.so; do
                [[ -f "$so" ]] || continue
                cp -L "$so" "$QT5_DST/$dir/"
                copy_deps "$so"
            done
        fi
    done
    echo "  + VLC empacotado: $VLC_SRC (Qt5 Wayland SHM + plugins)"
else
    echo "  ! Aviso: vlc nao encontrado no host; pulando."
fi

echo "=== [6/8] Lote 2 — App #6: Mozilla Thunderbird ESR (pt-BR, GTK3 + Wayland) ==="
TB_TAR="$CACHE_DIR/thunderbird/thunderbird-esr-pt-BR.tar.xz"
if [[ ! -s "$TB_TAR" ]]; then
    echo "  + Baixando Thunderbird ESR pt-BR oficial da Mozilla..."
    curl -fsSL --retry 3 "https://download.mozilla.org/?product=thunderbird-esr-latest-ssl&os=linux64&lang=pt-BR" -o "$TB_TAR"
fi
tar -xf "$TB_TAR" -C "$STAGE/opt"
if [[ -x "$STAGE/opt/thunderbird/thunderbird-bin" ]]; then
    copy_deps "$STAGE/opt/thunderbird/thunderbird-bin" "$STAGE/opt/thunderbird"
    [[ -f "$STAGE/opt/thunderbird/libxul.so" ]] && copy_deps "$STAGE/opt/thunderbird/libxul.so" "$STAGE/opt/thunderbird"
    for so in "$STAGE/opt/thunderbird/"*.so; do
        [[ -f "$so" ]] && copy_deps "$so" "$STAGE/opt/thunderbird"
    done
    echo "  + Thunderbird ESR empacotado em /opt/thunderbird ($(du -sh "$STAGE/opt/thunderbird" | awk '{print $1}'))"
fi

echo "=== [7/8] Base compartilhada GTK3/Qt/Wayland, fontes, XKB, MIME, librsvg e gdk-pixbuf ==="
for lib in \
    /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 \
    /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 \
    /usr/lib/x86_64-linux-gnu/libwayland-cursor.so.0 \
    /usr/lib/x86_64-linux-gnu/libcairo.so.2 \
    /usr/lib/x86_64-linux-gnu/librsvg-2.so.2 \
    /usr/lib/x86_64-linux-gnu/libasound.so.2; do
    if [[ -f "$lib" ]]; then
        copy_lib_file "$lib"
        copy_deps "$lib"
    fi
done
for dir in \
    usr/share/X11/xkb usr/share/X11/locale etc/libreoffice usr/share/libreoffice \
    usr/share/liblangtag usr/share/libexttextcat etc/fonts usr/share/fontconfig \
    usr/share/glib-2.0/schemas usr/share/icons/hicolor usr/share/icons/Adwaita/symbolic \
    usr/share/mime etc/ssl/certs; do
    if [[ -d "/$dir" ]]; then
        mkdir -p "$STAGE/$dir"
        cp -a "/$dir/." "$STAGE/$dir/" 2>/dev/null || true
    fi
done
cp scripts/yasmin-writer.xkb "$STAGE/usr/share/X11/xkb/symbols/yasmin" 2>/dev/null || true
cp kernel/assets/arial.ttf kernel/assets/arial_bold.ttf "$STAGE/usr/share/fonts/" 2>/dev/null || true
printf '%s\n' '<fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fontconfig</cachedir></fontconfig>' > "$STAGE/etc/fonts/fonts.conf"

# Substitui gdk-pixbuf com glycin por versao in-process (Debian 13) + SVG loader
PIXBUF=/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0
if [[ -f "$PIXBUF" ]] && ldd "$PIXBUF" 2>/dev/null | grep -q libglycin; then
    echo "  + Aplicando gdk-pixbuf in-process (Debian 13) + SVG loader..."
    [[ -s "$CACHE_DIR/pixbuf/pixbuf.deb" ]] || \
        curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/g/gdk-pixbuf/libgdk-pixbuf-2.0-0_2.42.12+dfsg-4+deb13u1_amd64.deb" -o "$CACHE_DIR/pixbuf/pixbuf.deb"
    [[ -s "$CACHE_DIR/pixbuf/libjpeg62.deb" ]] || \
        curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/libj/libjpeg-turbo/libjpeg62-turbo_2.1.5-4+deb13u1_amd64.deb" -o "$CACHE_DIR/pixbuf/libjpeg62.deb" 2>/dev/null || \
        curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/libj/libjpeg-turbo/libjpeg62-turbo_2.1.5-4_amd64.deb" -o "$CACHE_DIR/pixbuf/libjpeg62.deb"
    dpkg-deb -x "$CACHE_DIR/pixbuf/pixbuf.deb" "$DEBS/pixroot"
    dpkg-deb -x "$CACHE_DIR/pixbuf/libjpeg62.deb" "$DEBS/pixroot"
    rm -f "$STAGE/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0" "$STAGE/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0"
    cp -L "$DEBS/pixroot/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0" "$STAGE/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0"
    ln -sf /usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0 "$STAGE/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0"
    cp -L "$DEBS/pixroot/usr/lib/x86_64-linux-gnu/libjpeg.so.62" "$STAGE/usr/lib/x86_64-linux-gnu/libjpeg.so.62"
    ln -sf /usr/lib/x86_64-linux-gnu/libjpeg.so.62 "$STAGE/lib/x86_64-linux-gnu/libjpeg.so.62"
    mkdir -p "$STAGE/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders"
    cp -a "$DEBS/pixroot/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/." "$STAGE/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/" 2>/dev/null || true
    if [[ -f /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader_svg.so ]]; then
        cp -L /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader_svg.so "$STAGE/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/"
        copy_deps /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader_svg.so
        cat > "$STAGE/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache" <<'EOF'
# GdkPixbuf Image Loader Modules file (Yasmin OS Batch 2)
"/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader_svg.so"
"svg" 6 "gdk-pixbuf" "Scalable Vector Graphics" "LGPL"
"image/svg+xml" "image/svg" "image/svg-xml" "image/vnd.adobe.svg+xml" "text/xml-svg" "image/svg+xml-compressed" ""
"svg" "svgz" "svg.gz" ""
" <svg" "*    " 100
" <!DOCTYPE svg" "*             " 100

EOF
    fi
fi

# Limpa docs/locales extras para manter a ISO compacta (preservando pt_BR e en)
rm -rf "$STAGE/usr/share/doc" "$STAGE/usr/share/man" "$STAGE/usr/share/gtk-doc"
if [[ -d "$STAGE/usr/share/locale" ]]; then
    find "$STAGE/usr/share/locale" -mindepth 1 -maxdepth 1 ! -name 'pt_BR' ! -name 'pt' ! -name 'en*' -exec rm -rf {} +
fi

# Passe final de resolucao + auditoria ldd dos 6 apps + plugins Qt Wayland
AUDIT_BINS=(
    "$STAGE/usr/local/bin/ollama"
    "$GIMP_BIN"
    "$STAGE/usr/lib/libreoffice/program/soffice.bin"
    "$STAGE/usr/bin/qbittorrent"
    "$STAGE/usr/bin/vlc"
    "$STAGE/usr/lib/x86_64-linux-gnu/vlc/plugins/gui/libqt_plugin.so"
    "$STAGE/usr/lib/x86_64-linux-gnu/qt6/plugins/platforms/libqwayland.so"
    "$STAGE/usr/lib/x86_64-linux-gnu/qt5/plugins/platforms/libqwayland-generic.so"
    "$STAGE/opt/thunderbird/thunderbird-bin"
)
EXTRA_LD="$STAGE/usr/lib/x86_64-linux-gnu:$STAGE/lib/x86_64-linux-gnu:$STAGE/usr/lib/libreoffice/program:$STAGE/usr/lib/x86_64-linux-gnu/vlc:$STAGE/opt/thunderbird"
for pass in 1 2; do
    for elf in "${AUDIT_BINS[@]}"; do
        [[ -n "$elf" && -f "$elf" ]] && copy_deps "$elf" "$EXTRA_LD"
    done
done
echo "  + Auditoria ldd dos binarios Batch 1+2:"
for elf in "${AUDIT_BINS[@]}"; do
    [[ -n "$elf" && -f "$elf" ]] || continue
    missing=$(LD_LIBRARY_PATH="$EXTRA_LD" ldd "$elf" 2>/dev/null | grep "not found" || true)
    if [[ -n "$missing" ]]; then
        echo "    [AVISO] ${elf#$STAGE}: libs faltantes:"
        echo "$missing" | sed 's/^/      /'
    else
        echo "    [OK] ${elf#$STAGE}: todas as .so resolvidas!"
    fi
done

echo "=== [8/8] Gerando $OUT_ROOTFS e ISO autocontida $OUT_ISO ==="
USED_MB=$(du -sm "$STAGE" | awk '{print $1}')
IMG_MB=$(( USED_MB + USED_MB / 6 + 96 ))
echo "  + Conteudo deduplicado (6 apps): ${USED_MB} MB -> imagem EXT2: ${IMG_MB} MB"
mkdir -p "$(dirname "$OUT_ROOTFS")"
rm -f "$OUT_ROOTFS"
truncate -s "${IMG_MB}M" "$OUT_ROOTFS"
/sbin/mke2fs -q -t ext2 -b 4096 -L LINUX_ROOTFS -d "$STAGE" "$OUT_ROOTFS"

xorriso -osirrox on -indev "$BASE_ISO" -extract / "$ISO_DIR" 2>/dev/null
chmod -R u+w "$ISO_DIR"
cp "$KERNEL_BIN" "$ISO_DIR/boot/yasmin-kernel"
cp "$OUT_ROOTFS" "$ISO_DIR/boot/rootfs.ext2"
cat > "$ISO_DIR/boot/limine/limine.conf" <<'EOF'
timeout: 3

/Yasmin OS 1.0.0-rc.2 (Aero + Apps Lotes 1 e 2)
    protocol: limine
    path: boot():/boot/yasmin-kernel
    module_path: boot():/EFI/BOOT/BOOTX64.EFI
    module_path: boot():/boot/yasmin-kernel
    module_path: boot():/boot/limine/limine.conf
    module_path: boot():/boot/rootfs.ext2
EOF

xorriso -as mkisofs \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    "$ISO_DIR" -o "$OUT_ISO" 2>&1 | tail -n 3
./limine/limine bios-install "$OUT_ISO" 2>&1 | tail -n 2
ls -lh "$OUT_ROOTFS" "$OUT_ISO"
echo "=== [OK] ISO Batch 2 pronta (6 apps nativos): $OUT_ISO ==="

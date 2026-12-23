#!/usr/bin/env bash
# Constroi a ISO autocontida do Yasmin OS com o Lote 1 de apps Linux nativos embutidos em /boot/rootfs.ext2:
#   1. Ollama (CLI + servidor HTTP 127.0.0.1:11434)
#   2. GIMP 3 (GTK3 + GEGL + Wayland)
#   3. LibreOffice Writer/Calc (GTK3 + Wayland)
#
# Funciona 100% sem sudo (usa binarios instalados no host + apt-get download / dpkg-deb -x).
set -euo pipefail
cd "$(dirname "$0")/.."

OUT_ISO="${1:-yasmin-os-batch1.iso}"
OUT_ROOTFS="${2:-target/batch1_rootfs.ext2}"
KERNEL_BIN="target/x86_64-unknown-none/release/yasmin-kernel"
BASE_ISO="yasmin-os.iso"

if [[ ! -f "$KERNEL_BIN" ]]; then
    echo "Compile o kernel primeiro: cargo build --release --manifest-path kernel/Cargo.toml" >&2
    exit 1
fi
if [[ ! -f "$BASE_ISO" ]]; then
    echo "ISO base $BASE_ISO nao encontrada." >&2
    exit 1
fi

STAGE=$(mktemp -d /tmp/yasmin_batch1_rootfs.XXXXXX)
DEBS=$(mktemp -d /tmp/yasmin_batch1_debs.XXXXXX)
ISO_DIR=$(mktemp -d /tmp/yasmin_batch1_iso.XXXXXX)
trap 'rm -rf -- "$STAGE" "$DEBS" "$ISO_DIR"' EXIT

mkdir -p "$STAGE"/{bin,etc,lib/x86_64-linux-gnu,lib64,usr/bin,usr/local/bin,usr/lib/x86_64-linux-gnu,usr/share/fonts,tmp,run/user/0,dev/shm,home/yasmin}
printf 'NAME="Yasmin OS Linux RootFS (Batch 1: Ollama + GIMP + LibreOffice)"\nID=yasmin-linux\n' > "$STAGE/etc/os-release"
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

echo "=== [1/5] Empacotando App #1: Ollama ==="
OLLAMA_SRC=$(command -v ollama || true)
if [[ -n "$OLLAMA_SRC" && -x "$OLLAMA_SRC" ]]; then
    cp -L "$OLLAMA_SRC" "$STAGE/usr/local/bin/ollama"
    chmod +x "$STAGE/usr/local/bin/ollama"
    ln -sf /usr/local/bin/ollama "$STAGE/usr/bin/ollama"
    copy_deps "$OLLAMA_SRC"
    echo "  + Ollama empacotado: $OLLAMA_SRC ($(du -sh "$STAGE/usr/local/bin/ollama" | awk '{print $1}'))"
else
    echo "  ! Aviso: ollama nao encontrado no host; pulando."
fi

echo "=== [2/5] Empacotando App #2: GIMP 3 (GTK3 + GEGL + Babl via apt-get download) ==="
(
    cd "$DEBS"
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
    for deb in *.deb; do
        [[ -f "$deb" ]] || continue
        dpkg-deb -x "$deb" "$STAGE"
    done
)
GIMP_BIN=""
for cand in "$STAGE/usr/bin/gimp-3.2" "$STAGE/usr/bin/gimp-3.0" "$STAGE/usr/bin/gimp"; do
    if [[ -f "$cand" ]]; then
        GIMP_BIN="$cand"
        break
    fi
done
if [[ -n "$GIMP_BIN" ]]; then
    ln -sf "/${GIMP_BIN#$STAGE/}" "$STAGE/usr/bin/gimp" 2>/dev/null || true
    copy_deps "$GIMP_BIN" "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0:$STAGE/usr/lib/x86_64-linux-gnu"
    for so in "$STAGE/usr/lib/x86_64-linux-gnu/"libgimp*.so* "$STAGE/usr/lib/x86_64-linux-gnu/"libgegl*.so* "$STAGE/usr/lib/x86_64-linux-gnu/"libbabl*.so*; do
        [[ -f "$so" ]] && copy_deps "$so" "$STAGE/usr/lib/x86_64-linux-gnu"
    done
    # Copy deps for core GIMP C file-format plug-ins and drop unbundled Python/Scheme/Vala plug-ins
    if [[ -d "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins" ]]; then
        find "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins" -type f \( -name '*.py' -o -name '*.scm' \) -exec rm -rf {} +
        rm -rf "$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/extensions/org.gimp.extension.goat-exercises"
        for p in file-png file-jpeg file-bmp file-gif-load file-gif-export; do
            pbin="$STAGE/usr/lib/x86_64-linux-gnu/gimp/3.0/plug-ins/$p/$p"
            [[ -f "$pbin" ]] && copy_deps "$pbin" "$STAGE/usr/lib/x86_64-linux-gnu"
        done
    fi
    # Remove giant optional docs/locales from GIMP to keep ISO lean while keeping pt_BR + en
    rm -rf "$STAGE/usr/share/doc" "$STAGE/usr/share/man" "$STAGE/usr/share/gtk-doc"
    if [[ -d "$STAGE/usr/share/locale" ]]; then
        find "$STAGE/usr/share/locale" -mindepth 1 -maxdepth 1 ! -name 'pt_BR' ! -name 'pt' ! -name 'en*' -exec rm -rf {} +
    fi
    echo "  + GIMP empacotado: ${GIMP_BIN#$STAGE}"
else
    echo "  ! Aviso: binario GIMP nao extraido."
fi

echo "=== [3/5] Empacotando App #3: LibreOffice (GTK3 + Wayland) ==="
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
    # Trim unused help/gallery media to keep ISO compact
    rm -rf "$STAGE$LO_DIR/help" "$STAGE$LO_DIR/share/gallery"
    echo "  + LibreOffice empacotado: $LO_DIR"
else
    echo "  ! Aviso: LibreOffice nao encontrado no host; pulando."
fi

echo "=== [4/5] Base compartilhada GTK3/Wayland, fontes, XKB, MIME e gdk-pixbuf ==="
for lib in /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 /usr/lib/x86_64-linux-gnu/libcairo.so.2 /usr/lib/x86_64-linux-gnu/librsvg-2.so.2; do
    if [[ -f "$lib" ]]; then
        copy_lib_file "$lib"
        copy_deps "$lib"
    fi
done
for dir in usr/share/X11/xkb usr/share/X11/locale etc/libreoffice usr/share/libreoffice usr/share/liblangtag usr/share/libexttextcat etc/fonts usr/share/fontconfig usr/share/glib-2.0/schemas usr/share/icons/hicolor usr/share/icons/Adwaita/symbolic usr/share/mime; do
    if [[ -d "/$dir" ]]; then
        mkdir -p "$STAGE/$dir"
        cp -a "/$dir/." "$STAGE/$dir/" 2>/dev/null || true
    fi
done
cp scripts/yasmin-writer.xkb "$STAGE/usr/share/X11/xkb/symbols/yasmin" 2>/dev/null || true
cp kernel/assets/arial.ttf kernel/assets/arial_bold.ttf "$STAGE/usr/share/fonts/" 2>/dev/null || true
printf '%s\n' '<fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fontconfig</cachedir></fontconfig>' > "$STAGE/etc/fonts/fonts.conf"

# Ensure gdk-pixbuf without external glycin sandbox + SVG loader
PIXBUF=/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0
if [[ -f "$PIXBUF" ]] && ldd "$PIXBUF" 2>/dev/null | grep -q libglycin; then
    echo "  + Substituindo gdk-pixbuf com glycin por versao in-process (Debian 13)..."
    curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/g/gdk-pixbuf/libgdk-pixbuf-2.0-0_2.42.12+dfsg-4+deb13u1_amd64.deb" -o "$DEBS/pixbuf.deb"
    curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/libj/libjpeg-turbo/libjpeg62-turbo_2.1.5-4+deb13u1_amd64.deb" -o "$DEBS/libjpeg62.deb" 2>/dev/null || \
    curl -fsSL --retry 2 "https://deb.debian.org/debian/pool/main/libj/libjpeg-turbo/libjpeg62-turbo_2.1.5-4_amd64.deb" -o "$DEBS/libjpeg62.deb"
    dpkg-deb -x "$DEBS/pixbuf.deb" "$DEBS/pixroot"
    dpkg-deb -x "$DEBS/libjpeg62.deb" "$DEBS/pixroot"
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
# GdkPixbuf Image Loader Modules file (Yasmin OS Batch 1)
"/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader_svg.so"
"svg" 6 "gdk-pixbuf" "Scalable Vector Graphics" "LGPL"
"image/svg+xml" "image/svg" "image/svg-xml" "image/vnd.adobe.svg+xml" "text/xml-svg" "image/svg+xml-compressed" ""
"svg" "svgz" "svg.gz" ""
" <svg" "*    " 100
" <!DOCTYPE svg" "*             " 100

EOF
    fi
fi

# Resolve any remaining missing libs from host /usr/lib/x86_64-linux-gnu
for pass in 1 2; do
    for elf in "$STAGE/usr/local/bin/ollama" "$GIMP_BIN" "$STAGE/usr/lib/libreoffice/program/soffice.bin"; do
        [[ -n "$elf" && -f "$elf" ]] && copy_deps "$elf" "$STAGE/usr/lib/x86_64-linux-gnu:$STAGE/usr/lib/libreoffice/program"
    done
done
# Audit missing shared libraries for Batch 1 binaries
echo "  + Auditoria ldd dos binarios Batch 1:"
for elf in "$STAGE/usr/local/bin/ollama" "$GIMP_BIN" "$STAGE/usr/lib/libreoffice/program/soffice.bin"; do
    [[ -n "$elf" && -f "$elf" ]] || continue
    missing=$(LD_LIBRARY_PATH="$STAGE/usr/lib/x86_64-linux-gnu:$STAGE/lib/x86_64-linux-gnu:$STAGE/usr/lib/libreoffice/program" \
        ldd "$elf" 2>/dev/null | grep "not found" || true)
    if [[ -n "$missing" ]]; then
        echo "    [AVISO] ${elf#$STAGE}: libs faltantes:"
        echo "$missing" | sed 's/^/      /'
    else
        echo "    [OK] ${elf#$STAGE}: todas as .so resolvidas!"
    fi
done

echo "=== [5/5] Gerando $OUT_ROOTFS e ISO autocontida $OUT_ISO ==="
USED_MB=$(du -sm "$STAGE" | awk '{print $1}')
IMG_MB=$(( USED_MB + USED_MB / 6 + 64 ))
echo "  + Conteudo deduplicado: ${USED_MB} MB -> imagem EXT2: ${IMG_MB} MB"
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

/Yasmin OS 1.0.0-rc.2 (Aero + Apps Batch 1: Ollama, GIMP, LibreOffice)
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
echo "=== [OK] ISO Batch 1 pronta: $OUT_ISO ==="

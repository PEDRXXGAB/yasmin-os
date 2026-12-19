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
echo "yasmin:x:0:0:Yasmin OS:/home/yasmin:/bin/sh" >"$stage/etc/passwd"
# The generic VCL backend only speaks X11. Use the matching GTK3 package.
gtk=libvclplug_gtk3lo.so
if [[ ! -f "$lo_dir/program/$gtk" ]]; then
    version=$(dpkg-query -W -f='${Version}' libreoffice-core)
    (cd "$stage" && apt-get download "libreoffice-gtk3=$version" && dpkg-deb -x libreoffice-gtk3_*.deb .)
    unlink "$stage"/libreoffice-gtk3_*.deb
fi
# Install the translation matching the Writer binaries, without changing WSL.
if [[ ! -f "$stage$lo_dir/share/registry/Langpack-pt-BR.xcd" ]]; then
    version=$(dpkg-query -W -f='${Version}' libreoffice-core)
    (cd "$stage" && apt-get download "libreoffice-l10n-pt-br=$version" && dpkg-deb -x libreoffice-l10n-pt-br_*.deb .)
    unlink "$stage"/libreoffice-l10n-pt-br_*.deb
fi
mkdir -p "$stage/usr/lib/locale/pt_BR.utf8"
localedef --no-archive -i pt_BR -f UTF-8 "$stage/usr/lib/locale/pt_BR.utf8"
# Include the registry, fonts and theme files referenced by Ubuntu symlinks.
for dir in usr/share/libexttextcat usr/share/liblangtag usr/share/X11/xkb usr/share/X11/locale etc/libreoffice usr/share/libreoffice etc/fonts usr/share/fontconfig usr/share/glib-2.0/schemas usr/share/icons/Adwaita usr/share/icons/hicolor usr/share/mime var/lib/libreoffice; do
    if [[ -d /$dir ]]; then
        mkdir -p "$stage/$dir"
        cp -a "/$dir/." "$stage/$dir/"
    fi
done
cp scripts/yasmin-writer.xkb "$stage/usr/share/X11/xkb/symbols/yasmin"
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

# GTK needs an in-process loader: the guest cannot spawn glycin's sandbox.
# Keep the compatibility library private to Writer. Only download through
# Ubuntu's signed index, with a separate apt cache, never install on the host.
pixbuf=/usr/lib/x86_64-linux-gnu/libgdk_pixbuf-2.0.so.0
if ldd "$pixbuf" | grep 'libglycin' >/dev/null; then
    compat=$(mktemp -d "$stage/.pixbuf.XXXXXX")
    mkdir -p "$compat/lists/partial"
    (
        cd "$compat"
        echo 'deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] http://archive.ubuntu.com/ubuntu noble-updates main' >compat.list
        opts=(-o Dir::Etc::sourcelist="$PWD/compat.list" -o Dir::Etc::sourceparts=- -o Dir::State::lists="$PWD/lists" -o Acquire::Languages=none -o Dir::Cache="$PWD")
        apt-get "${opts[@]}" update
        apt-get "${opts[@]}" download libgdk-pixbuf-2.0-0/noble-updates
        dpkg-deb -x libgdk-pixbuf-2.0-0_*.deb pix
    )
    cp -L "$compat/pix$pixbuf" "$stage$lo_dir/program/"
    rm -rf -- "$compat"
fi
modules=/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0
mkdir -p "$stage$modules/loaders"
cp "$modules/loaders.cache" "$stage$modules/"
cp "$modules/loaders/libpixbufloader_svg.so" "$stage$modules/loaders/"
copy_deps "$modules/loaders/libpixbufloader_svg.so"
export LD_LIBRARY_PATH="$lo_dir/program"
copy_deps "$stage/usr/lib/libreoffice/program/$gtk"
copy_deps "$lo_dir/program/soffice.bin"
for so in "$lo_dir/program/"*.so; do
    [[ -f "$so" ]] && copy_deps "$so"
done

[[ -d /usr/share/fonts/truetype ]] && cp -a /usr/share/fonts/truetype "$stage/usr/share/fonts/" || true
truncate -s 1536M "$out"
mke2fs -q -t ext2 -b 4096 -L LIBREOFFICE_ROOT -d "$stage" "$out"
echo "[OK] $out criado (1.5 GB EXT2 com LibreOffice + deps)!"

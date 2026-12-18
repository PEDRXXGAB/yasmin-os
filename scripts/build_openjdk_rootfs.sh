#!/usr/bin/env bash
# Empacota OpenJDK + bibliotecas Mesa/llvmpipe (libGL / libwayland-egl) em imagem EXT2 para a Fase 03 (Minecraft).
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-java_rootfs.img}
java_bin=$(command -v java || true)
if [[ -z "$java_bin" ]]; then
    echo "OpenJDK nao encontrado. Instale: sudo apt install openjdk-17-jre mesa-utils libgl1-mesa-dri libwayland-egl1" >&2
    exit 1
fi
java_real=$(readlink -f "$java_bin")
java_home=$(dirname "$(dirname "$java_real")")

stage=$(mktemp -d /tmp/yasmin_java_rootfs.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT

mkdir -p "$stage"/{bin,etc,lib/x86_64-linux-gnu,lib64,usr/lib/x86_64-linux-gnu,usr/lib/jvm/java,usr/share/fonts,tmp,home/yasmin}
cp -a "$java_home/." "$stage/usr/lib/jvm/java/"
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

copy_deps "$java_real"
for so in "$java_home/lib/"*.so /usr/lib/x86_64-linux-gnu/libwayland-egl.so* /usr/lib/x86_64-linux-gnu/libGL.so* /usr/lib/x86_64-linux-gnu/libEGL.so*; do
    [[ -f "$so" ]] || continue
    rel="${so#/}"
    mkdir -p "$stage/$(dirname "$rel")"
    cp -L "$so" "$stage/$rel" 2>/dev/null || true
    copy_deps "$so"
done

truncate -s 1024M "$out"
mke2fs -q -t ext2 -b 4096 -L JAVA_ROOTFS -d "$stage" "$out"
echo "[OK] $out criado (1 GB EXT2 com OpenJDK + Mesa/EGL)!"

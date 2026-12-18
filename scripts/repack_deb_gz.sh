#!/usr/bin/env bash
# Converte qualquer pacote .deb (data.tar.xz / data.tar.zst) para data.tar.gz compativel com o instalador nativo do Yasmin OS.
set -euo pipefail
if [[ $# -lt 1 ]]; then
    echo "Uso: $0 pacote.deb [saida.deb]" >&2
    exit 1
fi
in_deb=$1
out_deb=${2:-"${in_deb%.deb}-gz.deb"}
work=$(mktemp -d /tmp/yasmin_repack_deb.XXXXXX)
trap 'rm -rf -- "$work"' EXIT

ar x --output="$work" "$in_deb"
for base in control data; do
    if [[ -f "$work/$base.tar.xz" ]]; then
        xz -d -c "$work/$base.tar.xz" | gzip -9 > "$work/$base.tar.gz"
        rm -f "$work/$base.tar.xz"
    elif [[ -f "$work/$base.tar.zst" ]]; then
        zstd -d -c "$work/$base.tar.zst" | gzip -9 > "$work/$base.tar.gz"
        rm -f "$work/$base.tar.zst"
    fi
done

(cd "$work" && ar rcs "$OLDPWD/$out_deb" debian-binary control.tar.* data.tar.*)
echo "[OK] Pacote convertido: $out_deb (pronto para ypkg deb no Yasmin OS)"

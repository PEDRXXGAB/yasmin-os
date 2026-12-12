#!/usr/bin/env bash
# Script seguro para gravar o Yasmin OS v3.0 em um Pendrive UEFI real!
# Uso: sudo ./scripts/flash-usb.sh /dev/sdX
set -e

ISO="yasmin-os.iso"
if [ ! -f "$ISO" ]; then
    echo "ERRO: $ISO nao encontrado. Compile primeiro com: YASMIN_BUILD_ONLY=1 ./scripts/run.sh"
    exit 1
fi

if [ -z "$1" ]; then
    echo "=== Gravador de Pendrive UEFI - Yasmin OS v3.0 ==="
    echo "Uso: sudo $0 /dev/sdX"
    echo ""
    echo "Discos removiveis detectados:"
    lsblk -d -o NAME,SIZE,MODEL,TRAN | grep -E "usb|NAME" || lsblk -d -o NAME,SIZE,MODEL
    echo ""
    echo "Dicas de BIOS para Boot em PC Real:"
    echo "  1. Desative o 'Secure Boot' na BIOS/UEFI"
    echo "  2. Mantenha o modo 'UEFI' ativado (o Yasmin OS usa UEFI GOP + Limine)"
    echo "  3. Apos iniciar, rode 'hwcheck' no Prompt para auditar seu hardware!"
    exit 0
fi

DEV="$1"
echo "ATENCAO: TODOS OS DADOS EM $DEV SERAO APAGADOS!"
read -r -p "Digite SIM para gravar $ISO em $DEV: " CONF
if [ "$CONF" != "SIM" ]; then
    echo "Cancelado."
    exit 1
fi

dd if="$ISO" of="$DEV" bs=4M status=progress oflag=sync
sync
echo "[OK] Yasmin OS gravado com sucesso em $DEV! Reinicie o PC e escolha o pendrive no menu UEFI."

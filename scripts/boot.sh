#!/usr/bin/env bash
# Boot existing images without rebuilding or formatting the disk.
set -euo pipefail

if [[ $# -lt 2 || $# -gt 3 ]]; then
    printf 'Uso: %s ISO DISCO [RAM]\n' "$0" >&2
    exit 2
fi
iso=$(realpath -e -- "$1")
disk=$(realpath -e -- "$2")
ram=${3:-${YASMIN_QEMU_RAM:-4G}}
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
set -a
source "$root/scripts/project.env"
set +a
cd "$root"

cpu_args=(-cpu max)
if [[ -r /dev/kvm && -w /dev/kvm ]]; then
    cpu_args=(-enable-kvm -cpu host)
fi

cpus=4
# Auxiliary CPUs currently spin without running user threads.
if [[ ${disk##*/} == disk_firefox.img ]]; then
    cpus=1
    ram=${3:-6G}
fi
args=(-M q35 "${cpu_args[@]}" -smp "${YASMIN_QEMU_CPUS:-${YASMIN_CPUS:-$cpus}}" -m "$ram" -boot order=d -rtc base=utc
      -cdrom "$iso"
      -drive "id=disk_c,file=$disk,if=none,format=raw" -device ide-hd,drive=disk_c,bus=ide.0
      -netdev user,id=net0,hostfwd=tcp::8080-:80,hostfwd=tcp::2121-:21,hostfwd=tcp::2100-:2100,hostfwd=tcp::2323-:2323,hostfwd=tcp::9000-:9000
      -device e1000e,netdev=net0 -device qemu-xhci -device usb-tablet -serial stdio -no-reboot -no-shutdown)
if [[ -f /usr/share/OVMF/OVMF_CODE_4M.fd && -f /usr/share/OVMF/OVMF_VARS_4M.fd ]]; then
    mkdir -p target
    [[ -f target/OVMF_VARS_4M.fd ]] || cp /usr/share/OVMF/OVMF_VARS_4M.fd target/OVMF_VARS_4M.fd
    args+=(-drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd
           -drive if=pflash,unit=1,format=raw,file=target/OVMF_VARS_4M.fd)
fi
exec python3 -B scripts/wifi_bridge.py --audio qemu-system-x86_64 "${args[@]}"

#!/usr/bin/env python3
"""Smoke test do driver VirtIO-Net (legacy split virtqueues) no QEMU."""
import os, subprocess, sys, time

WORKDIR = "/tmp/yasmin_virtio_test"
os.makedirs(WORKDIR, exist_ok=True)

OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS_4M.fd"
if not os.path.exists(OVMF_CODE):
    OVMF_CODE = "/usr/share/OVMF/OVMF_CODE.fd"
    OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS.fd"

OVMF_VARS = f"{WORKDIR}/ovmf_vars.fd"
SERIAL = f"{WORKDIR}/serial.log"
subprocess.run(["cp", OVMF_VARS_SRC, OVMF_VARS], check=True)
if os.path.exists(SERIAL):
    os.remove(SERIAL)

cmd = [
    "qemu-system-x86_64", "-M", "q35", "-smp", "2", "-m", "512M",
    "-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={OVMF_CODE}",
    "-drive", f"if=pflash,unit=1,format=raw,file={OVMF_VARS}",
    "-boot", "order=d",
    "-cdrom", "yasmin-os.iso",
    "-netdev", "user,id=net0",
    "-device", "virtio-net-pci,disable-modern=on,netdev=net0",
    "-display", "none",
    "-serial", f"file:{SERIAL}",
    "-no-shutdown",
]
proc = subprocess.Popen(cmd)
virtio_ok = False
dhcp_ok = False
try:
    t0 = time.time()
    while time.time() - t0 < 45.0:
        if os.path.exists(SERIAL):
            log = open(SERIAL, errors="ignore").read()
            virtio_ok = "VirtIO-Net" in log and "ativo com virtqueues" in log
            dhcp_ok = "[DHCP] IP=10.0.2.15" in log
            if virtio_ok and dhcp_ok:
                break
        time.sleep(0.35)
finally:
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except Exception:
        proc.kill()

print(f"[VirtIO-Net CI] virtqueues={virtio_ok} dhcp={dhcp_ok}")
if not (virtio_ok and dhcp_ok):
    if os.path.exists(SERIAL):
        print(open(SERIAL, errors="ignore").read()[-2000:])
    sys.exit(1)

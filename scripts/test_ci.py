#!/usr/bin/env python3
r"""
Suite de Testes Automatizados de Integracao do Yasmin OS v7.0 no QEMU (CI / Local).
Valida:
  1. Boot UEFI + SMP + AHCI SATA + FAT32 C:\ + DHCP e1000e
  2. Execucao de binario Linux glibc -static real (LINUXRL.ELF -> exit=0)
  3. Execucao de binario Windows PE32+ com Registro + Unicode W (REGDEMO.EXE -> exit=0)
  4. Servidor HTTP Ring 3 (HTTPD.ELF) respondendo requisicao TCP real do host via hostfwd!
"""
import os, socket, subprocess, sys, time, urllib.request

WORKDIR = "/tmp/yasmin_ci_test"
os.makedirs(WORKDIR, exist_ok=True)

OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS_4M.fd"
if not os.path.exists(OVMF_CODE):
    OVMF_CODE = "/usr/share/OVMF/OVMF_CODE.fd"
    OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS.fd"

OVMF_VARS = f"{WORKDIR}/ovmf_vars.fd"
DISK = f"{WORKDIR}/disk_c.img"
SOCK = f"{WORKDIR}/qmp.sock"
SERIAL = f"{WORKDIR}/serial.log"

subprocess.run(["cp", OVMF_VARS_SRC, OVMF_VARS], check=True)
subprocess.run(["cp", "disk_c.img", DISK], check=True)
with open(f"{WORKDIR}/oobe.ini", "w") as f:
    f.write("DONE=1\nUSER=Pedro\nPASS=\nABNT2=1\nBOOTS=2\n")
subprocess.run(["mcopy", "-o", "-i", f"{DISK}@@35M", f"{WORKDIR}/oobe.ini", "::/YASMIN/OOBE.INI"], check=True)
for p in (SOCK, SERIAL):
    if os.path.exists(p):
        os.remove(p)

cmd = [
    "qemu-system-x86_64", "-M", "q35", "-smp", "2", "-m", "512M",
    "-rtc", "base=localtime",
    "-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={OVMF_CODE}",
    "-drive", f"if=pflash,unit=1,format=raw,file={OVMF_VARS}",
    "-cdrom", "yasmin-os.iso",
    "-drive", f"id=disk_c,file={DISK},if=none,format=raw",
    "-device", "ide-hd,drive=disk_c,bus=ide.0",
    "-netdev", "user,id=net0,hostfwd=tcp:127.0.0.1:18080-:80,hostfwd=tcp:127.0.0.1:12121-:21",
    "-device", "e1000e,netdev=net0",
    "-display", "none",
    "-monitor", f"unix:{SOCK},server,nowait",
    "-serial", f"file:{SERIAL}",
    "-no-reboot", "-no-shutdown",
]
proc = subprocess.Popen(cmd)

for _ in range(60):
    if os.path.exists(SOCK):
        break
    time.sleep(0.25)

s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect(SOCK)
time.sleep(0.4)
s.recv(4096)

def mon(c, w=0.35):
    s.sendall((c + "\n").encode())
    time.sleep(w)
    try:
        s.settimeout(0.15)
        return s.recv(8192).decode(errors="ignore")
    except Exception:
        return ""

def send_text(txt):
    km = {' ': 'spc', '.': 'dot', '\n': 'ret', '-': 'minus'}
    for ch in txt:
        mon(f"sendkey {km.get(ch, ch.lower())}", 0.08)

def wait_serial(marker, timeout=30.0):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if os.path.exists(SERIAL):
            data = open(SERIAL, errors="ignore").read()
            if marker in data:
                return True
        time.sleep(0.35)
    return False

http_ok = False
http_body = ""
try:
    # Aguarda dinamicamente o boot + Desktop Aero + DHCP (funciona tanto local quanto em CI TCG lento!)
    wait_serial("[OK] Desktop Multitarefa Yasmin OS", timeout=50.0)
    time.sleep(2.0)

    # 1. Abre Prompt -> roda LINUXRL.ELF e inicia HTTPD.ELF (Servidor TCP real na porta 80)
    mon("sendkey meta_l", 0.6)
    send_text("prompt\n")
    time.sleep(1.0)
    send_text("linuxrl.elf\n")
    wait_serial("Soma(10..160) = 1360", timeout=15.0)
    time.sleep(0.5)

    send_text("httpd.elf\n")
    wait_serial("'HTTPD.ELF'", timeout=12.0)
    time.sleep(1.2)
    for attempt in range(8):
        try:
            with urllib.request.urlopen("http://127.0.0.1:18080/", timeout=5) as r:
                http_body = r.read().decode(errors="ignore")
                if "Yasmin OS" in http_body:
                    http_ok = True
                    break
        except Exception as e:
            print(f"[CI] Tentativa HTTP {attempt + 1}: {e}")
            time.sleep(0.8)

    # 2. Executa REGDEMO.EXE via Menu Iniciar (busca "regdemo")
    mon("sendkey meta_l", 0.6)
    send_text("regdemo\n")
    wait_serial("'REGISTRY.INI' gravado no disco", timeout=15.0)
    time.sleep(0.5)
finally:
    mon("quit", 0.3)
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except Exception:
        proc.kill()

log = open(SERIAL, errors="ignore").read() if os.path.exists(SERIAL) else ""
checks = {
    "Boot + Desktop OK": "[OK] Desktop Multitarefa Yasmin OS" in log,
    "SMP Multi-Core": "nucleos/threads CPU acordados" in log,
    "FAT32 C:\\ Montado": "[FAT32] Unidade C:\\ montada" in log,
    "DHCP IPv4": "[DHCP] IP=10.0.2.15" in log,
    "Linux glibc real (exit=0)": "Soma(10..160) = 1360" in log and "'LINUXRL.ELF'" in log and "exit=0" in log,
    "Win32 REGDEMO.EXE + REGISTRY.INI": "'REGISTRY.INI' gravado no disco" in log and "'REGDEMO.EXE'" in log,
    "HTTPD.ELF Servidor TCP Real (host->guest)": http_ok,
}

print("\n=== RESULTADO DOS TESTES AUTOMATIZADOS YASMIN OS v7.0 ===")
all_ok = True
for name, passed in checks.items():
    print(f"  [{'PASS' if passed else 'FAIL'}] {name}")
    if not passed:
        all_ok = False
if http_ok:
    print(f"  [HTTPD RESP] {http_body.strip()[:120]}...")
if not all_ok:
    print("\n--- ULTIMAS LINHAS DO LOG SERIAL ---")
    print("\n".join(log.splitlines()[-30:]))

sys.exit(0 if all_ok else 1)

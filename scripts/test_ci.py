#!/usr/bin/env python3
r"""
Suite de Testes Automatizados de Integracao do Yasmin OS 1.0.0-rc.2 no QEMU (CI / Local).
Valida:
  1. Boot UEFI + SMP + AHCI SATA + FAT32 C:\ + DHCP e1000e
  2. Execucao de binario Linux glibc -static real (LINUXRL.ELF -> exit=0)
  3. Execucao de binario Windows PE32+ com Registro + Unicode W (REGDEMO.EXE -> exit=0)
  4. Servidor HTTP Ring 3 (HTTPD.ELF) respondendo requisicao TCP real do host via hostfwd!
"""
import os, socket, subprocess, sys, time, urllib.request

WORKDIR = os.environ.get("YASMIN_CI_WORKDIR", "/tmp/yasmin_ci_test")
DISK = os.environ.get("YASMIN_DISK", "disk_c.img")
ISO = os.environ.get("YASMIN_ISO", "yasmin-os.iso")
os.makedirs(WORKDIR, exist_ok=True)

OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS_4M.fd"
if not os.path.exists(OVMF_CODE):
    OVMF_CODE = "/usr/share/OVMF/OVMF_CODE.fd"
    OVMF_VARS_SRC = "/usr/share/OVMF/OVMF_VARS.fd"

OVMF_VARS = f"{WORKDIR}/ovmf_vars.fd"
DISK = f"{WORKDIR}/{os.path.basename(DISK)}"
SOCK = f"{WORKDIR}/qmp.sock"
SERIAL = f"{WORKDIR}/serial.log"

subprocess.run(["cp", OVMF_VARS_SRC, OVMF_VARS], check=True)
subprocess.run(["cp", os.environ.get("YASMIN_DISK", "disk_c.img"), DISK], check=True)
with open(f"{WORKDIR}/oobe.ini", "w") as f:
    f.write("DONE=1\nUSER=Pedro\nPASS=\nABNT2=1\nBOOTS=2\n")
subprocess.run(["mcopy", "-o", "-i", f"{DISK}@@35M", f"{WORKDIR}/oobe.ini", "::/YASMIN/OOBE.CFG"], check=True)
with open(f"{WORKDIR}/apps_sel.cfg", "w") as f:
    f.write("DONE=1\n")
subprocess.run(["mcopy", "-o", "-i", f"{DISK}@@35M", f"{WORKDIR}/apps_sel.cfg", "::/YASMIN/APPS_SEL.CFG"], check=True)
# Fixtures somente no disco descartavel da VM.
def put_fixture(dest, data):
    subprocess.run(["mcopy","-o","-i",f"{DISK}@@35M","-",dest],input=data,check=True)
put_fixture("::/YASMIN/PKG.INI", b"PKG=piano\nBIN=PIANO.ELF\nVER=7.0\n")
def ensure_dir(path):
    if subprocess.run(["mdir","-i",f"{DISK}@@35M",f"{path}/."],capture_output=True).returncode != 0:
        subprocess.run(["mmd","-i",f"{DISK}@@35M",path],check=True,stdin=subprocess.DEVNULL)

ensure_dir("::/YASMIN/TESTBIN")
put_fixture("::/YASMIN/TESTBIN/VOLTA.TXT", b"restaurar na pasta original")
payload = bytes(range(256)) * 2500
for folder in ("FONTE","ALVO"):
    ensure_dir(f"::/YASMIN/{folder}")
put_fixture("::/YASMIN/FONTE/GRANDE.BIN",payload)
ensure_dir("::/USERS")
for user,volume in [("PEDRO",34),("CONVIDAD",68)]:
    ensure_dir(f"::/USERS/{user}")
    put_fixture(f"::/USERS/{user}/CONFIG.INI",f"WALLPAPER=1\nGLASS=2\nVOLUME={volume}\n".encode())
for p in (SOCK, SERIAL):
    if os.path.exists(p):
        os.remove(p)

cmd = [
    "qemu-system-x86_64", "-M", "q35", "-smp", "2", "-m", "512M",
    "-rtc", "base=localtime",
    "-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={OVMF_CODE}",
    "-drive", f"if=pflash,unit=1,format=raw,file={OVMF_VARS}",
    "-boot", "order=d",
    "-cdrom", ISO,
    "-drive", f"id=disk_c,file={DISK},if=none,format=raw",
    "-device", "ide-hd,drive=disk_c,bus=ide.0",
    "-netdev", "user,id=net0,hostfwd=tcp:127.0.0.1:18080-:80,hostfwd=tcp:127.0.0.1:12121-:21",
    "-device", "e1000e,netdev=net0",
    "-display", "none",
    "-monitor", f"unix:{SOCK},server,nowait",
    "-serial", f"file:{SERIAL}",
    "-no-shutdown",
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

def point(x,y):
    # Encosta no canto superior esquerdo, depois envia deltas PS/2 pequenos.
    for _ in range(16):
        mon("mouse_move -90 -90",0.10)
    while x or y:
        dx,dy=min(x,90),min(y,90)
        mon(f"mouse_move {dx} {dy}",0.15)
        x-=dx
        y-=dy

def click(button):
    mon(f"mouse_button {button}",0.25)
    mon("mouse_button 0",0.25)

def wait_serial(marker, timeout=30.0, offset=0):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if os.path.exists(SERIAL):
            data = open(SERIAL, errors="ignore").read()
            if marker in data[offset:]:
                return True
        time.sleep(0.35)
    return False

packages_ok = False
report_ok = False
http_ok = False
http_body = ""
try:
    # Aguarda dinamicamente o boot + Desktop Aero + DHCP (funciona tanto local quanto em CI TCG lento!)
    if not wait_serial("[OK] Desktop Multitarefa Yasmin OS", timeout=120.0):
        tail = "\n".join(open(SERIAL, errors="ignore").read().splitlines()[-40:]) if os.path.exists(SERIAL) else "(sem serial.log)"
        raise RuntimeError(f"Boot nao chegou ao desktop em 120s.\n--- SERIAL TAIL ---\n{tail}")
    time.sleep(2.0)

    # 1. Abre Prompt -> roda LINUXRL.ELF e inicia HTTPD.ELF (Servidor TCP real na porta 80)
    mon("sendkey meta_l", 0.6)
    send_text("store\n")
    mon("sendkey ret", 0.6)
    if not wait_serial("Store tetris instalado", timeout=15):
        raise RuntimeError("Instalacao pela Store falhou")
    mon("sendkey meta_l", 0.6)
    send_text("prompt\n")
    time.sleep(1.0)
    send_text("cd yasmin\n")
    mon("sendkey ctrl-t",0.5)
    send_text("write tab2.txt segunda\n")
    mon("sendkey ctrl-tab",0.5)
    send_text("write tab1.txt primeira\n")
    send_text("ypkg install space\n")
    if not wait_serial("ypkg install space [instalado]", timeout=12):
        raise RuntimeError("Falha ao instalar space")
    send_text("hwcheck export\n")
    report_ok = wait_serial("'HWINFO.TXT' gravado", timeout=18)
    time.sleep(0.5)
    send_text("linuxrl.elf\n")
    if not wait_serial("Soma(10..160) = 1360", timeout=35.0):
        send_text("linuxrl.elf\n")
        wait_serial("Soma(10..160) = 1360", timeout=35.0)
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

    mon("sendkey meta_l", 0.6)
    send_text("yasmin code\n")
    mon("sendkey ctrl-n", 0.6)
    send_text("print 71")
    mon("sendkey f5", 0.6)
    if not wait_serial("[Yasmin Code] 71", timeout=12):
        raise RuntimeError("F5 nao executou o programa do editor")
    mon("sendkey f2", 0.5)
    mon("sendkey ret", 0.6)
    if not wait_serial("'NOVO.BAS' gravado", timeout=12):
        raise RuntimeError("Salvar como falhou")
    mon("sendkey ctrl-c", 0.3)
    send_text("\nprint 72")
    mon("sendkey ctrl-c", 0.3)
    send_text("\n")
    mon("sendkey meta_l-v", 0.4)
    mon("sendkey down", 0.2)
    mon("sendkey down", 0.2)
    mon("sendkey ret", 0.4)
    mon("sendkey f5", 0.4)
    clipboard_ok = wait_serial("[Yasmin Code] 71 | 72 | 71", timeout=12)
    mon("sendkey f2",0.4)
    mon("sendkey ret",0.4)
    mon("sendkey esc",0.4)  # cancela a substituicao e preserva o arquivo salvo
    time.sleep(2)
    mon("sendkey meta_l",0.6)
    send_text("testbin\n")
    point(390,196)  # Explorer: VOLTA.TXT (depois de "..")
    click(2)
    mon("mouse_move 24 68",0.4)
    click(1)  # Enviar para Lixeira
    if not wait_serial(".DEL' gravado",timeout=8):
        raise RuntimeError("Falha ao mover o arquivo para a Lixeira")
    mon("sendkey ctrl-z",0.6)
    if not wait_serial("'VOLTA.TXT' gravado",timeout=8):
        raise RuntimeError("Falha ao desfazer a exclusao")
    point(390,196)
    click(2)
    mon("mouse_move 24 68",0.4)
    click(1)
    # 2. Executa REGDEMO.EXE via Menu Iniciar (busca "regdemo")
    mon("sendkey meta_l", 0.6)
    send_text("regdemo\n")
    wait_serial("'REGISTRY.INI' gravado no disco", timeout=15.0)
    time.sleep(0.5)
    # Reinicia a VM preservando o mesmo disco e valida o registro pelo shell.
    offset = len(open(SERIAL, errors="ignore").read())
    mon("system_reset")
    if not wait_serial("[OK] Desktop Multitarefa Yasmin OS", timeout=60, offset=offset):
        raise RuntimeError("Segundo boot nao chegou ao desktop")
    time.sleep(2)
    mon("sendkey meta_l", 0.6)
    send_text("prompt\n")
    time.sleep(1)
    for op, pkg, expected in [("info","tetris","instalado"), ("info","space","instalado"),
                              ("remove","tetris","disponivel"), ("info","tetris","disponivel"),
                              ("info","space","instalado")]:
        offset = len(open(SERIAL, errors="ignore").read())
        send_text(f"ypkg {op} {pkg}\n")
        if not wait_serial(f"ypkg {op} {pkg} [{expected}]", timeout=12, offset=offset):
            raise RuntimeError(f"Estado incorreto para {pkg}")
    packages_ok = True
    mon("sendkey meta_l", 0.6)
    send_text("novo.bas\n")
    mon("sendkey ret", 0.6)  # Recuperar rascunho
    mon("sendkey f5", 0.6)
    editor_ok = wait_serial("[Yasmin Code] 71 | 72 | 71", timeout=12, offset=offset)
    mon("sendkey meta_l-shift-s", 0.6)
    mon("mouse_button 1", 0.3)
    mon("mouse_move 20 15", 0.5)
    mon("mouse_button 0", 0.6)
    snip_ok = wait_serial(".BMP' gravado no disco", timeout=12, offset=offset)
    # Abrir a Lixeira a partir do Explorador e restaurar com um clique.
    mon("sendkey meta_l",0.6)
    send_text("testbin\n")
    point(220,291)
    click(1)
    point(390,196)
    mon("mouse_button 1", 0.1)
    mon("mouse_button 0", 0.1)
    mon("mouse_button 1", 0.1)
    mon("mouse_button 0", 0.2)
    trash_ok=wait_serial("'VOLTA.TXT' gravado",timeout=8,offset=offset)
    mon("sendkey meta_l",0.5)
    send_text("fonte\n")
    mon("sendkey ctrl-t",0.6)
    mon("sendkey meta_l",0.5)
    send_text("alvo\n")
    mon("sendkey ctrl-tab",0.6)
    point(390,196)
    click(2)
    mon("mouse_move 24 42",0.3)
    click(1)  # Copiar
    mon("sendkey ctrl-tab",0.6)
    point(390,255)
    click(2)
    mon("mouse_move 24 68",0.3)
    mon("mouse_button 1",0.05)
    mon("mouse_button 0",0.05)
    mon("sendkey esc",0.3)
    cancel_ok=wait_serial("[Explorer] Copia cancelada",8)
    point(390,255)
    click(2)
    mon("mouse_move 24 68",0.3)
    click(1)
    copy_ok=wait_serial("[Explorer] Copia concluida: 640000 bytes",30)
    offset = len(open(SERIAL, errors="ignore").read())
    mon("sendkey meta_l-l", 0.8)
    wait_serial("'CONFIG.INI' gravado", timeout=10, offset=offset)
    # Sai da capa animada (LockStage::Cover -> Sliding -> Credentials),
    # navega foco (0 -> 3 -> 4 Convidado), seleciona Convidado, volta para Desbloquear (0) e confirma
    offset = len(open(SERIAL, errors="ignore").read())
    mon("sendkey spc", 0.6)
    wait_serial("[SESSION] Tela de credenciais pronta", timeout=15, offset=offset)
    mon("sendkey tab", 0.4)   # 0 -> 3 (Pedro)
    mon("sendkey tab", 0.4)   # 3 -> 4 (Convidado)
    mon("sendkey ret", 0.5)   # select_lock_account(true)
    mon("sendkey tab", 0.4)   # 4 -> 0 (Desbloquear)
    mon("sendkey ret", 0.5)   # abre confirmacao de Convidado (focus=5)
    offset = len(open(SERIAL, errors="ignore").read())
    mon("sendkey ret", 0.8)   # confirma e desbloqueia como Convidado
    wait_serial("[SESSION] Desbloqueado como 'Convidado'", timeout=25, offset=offset)
    offset = len(open(SERIAL, errors="ignore").read())
    mon("sendkey meta_l-l", 0.8)
    wait_serial("'CONFIG.INI' gravado", timeout=10, offset=offset)
finally:
    mon("quit", 0.3)
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except Exception:
        proc.kill()

log = open(SERIAL, errors="ignore").read() if os.path.exists(SERIAL) else ""
def disk_bytes(path):
    result=subprocess.run(["mtype","-i",f"{DISK}@@35M","::/"+path],capture_output=True)
    return result.stdout if result.returncode==0 else None

checks = {
    "Cancelamento de copia": cancel_ok,
    "Copia em blocos entre abas do Explorador": copy_ok and disk_bytes("YASMIN/ALVO/GRANDE.BIN")==payload,
    "Abas do terminal com pastas independentes": disk_bytes("YASMIN/TAB1.TXT")==b"primeira\n" and disk_bytes("TAB2.TXT")==b"segunda\n",
    "Perfis Pedro e Convidado": all(f"VOLUME={v}".encode() in (disk_bytes(f"USERS/{u}/CONFIG.INI") or b"") and b"DARK=" in (disk_bytes(f"USERS/{u}/CONFIG.INI") or b"") for u,v in [("PEDRO",34),("CONVIDAD",68)]),
    "Editor F5, busca e recuperacao de rascunho": editor_ok and subprocess.check_output(["mtype","-i",f"{DISK}@@35M","::/YASMIN/NOVO.BAS"]).strip()==b"print 71",
    "Lixeira e restauracao apos reiniciar": trash_ok and subprocess.check_output(["mtype","-i",f"{DISK}@@35M","::/YASMIN/TESTBIN/VOLTA.TXT"])==b"restaurar na pasta original",
    "Clipboard Win+V": clipboard_ok,
    "Captura por selecao": snip_ok,
    "Pacotes persistentes apos reinicio": packages_ok,
    "Relatorio HWINFO.TXT": report_ok and b"PCI " in subprocess.check_output(["mtype", "-i", f"{DISK}@@35M", "::/YASMIN/HWINFO.TXT"]),
    "Boot + Desktop OK": "[OK] Desktop Multitarefa Yasmin OS" in log,
    "SMP Multi-Core": "nucleos/threads CPU acordados" in log,
    "FAT32 C:\\ Montado": "[FAT32] Unidade C:\\ montada" in log,
    "DHCP IPv4": "[DHCP] IP=10.0.2.15" in log,
    "Linux glibc real (exit=0)": "Soma(10..160) = 1360" in log and "'LINUXRL.ELF'" in log and "exit=0" in log,
    "Win32 REGDEMO.EXE + REGISTRY.INI": "'REGISTRY.INI' gravado no disco" in log and "'REGDEMO.EXE'" in log,
    "HTTPD.ELF Servidor TCP Real (host->guest)": http_ok,
}

print("\n=== RESULTADO DOS TESTES AUTOMATIZADOS YASMIN OS 1.0.0-rc.2 ===")
all_ok = True
for name, passed in checks.items():
    print(f"  [{'PASS' if passed else 'FAIL'}] {name}")
    if not passed:
        all_ok = False
if http_ok:
    print(f"  [HTTPD RESP] {http_body.strip()[:120]}...")
if not all_ok:
    interesting = [
        line for line in log.splitlines()
        if any(k in line for k in ("LINUXRL", "linuxrl", "Soma(", "exit=", "[IDT]", "FAULT", "ENOSYS", "HTTPD", "REGDEMO", "REGISTRY", "HWINFO"))
    ]
    if interesting:
        print("\n--- DIAGNOSTICO DO LOG SERIAL (SUBSISTEMAS / FALHAS) ---")
        print("\n".join(interesting[-40:]))
    print("\n--- ULTIMAS LINHAS DO LOG SERIAL ---")
    print("\n".join(log.splitlines()[-30:]))

sys.exit(0 if all_ok else 1)

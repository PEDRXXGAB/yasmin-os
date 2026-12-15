"""Local, read-only Wi-Fi display for Yasmin OS under QEMU. No credentials."""
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import time


def output(*args):
    raw = subprocess.check_output(args, stderr=subprocess.DEVNULL, timeout=5)
    try:
        return raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        return raw.decode("cp850", "replace")


def windows(networks, interfaces):
    connected = set()
    rows = {}
    # Only SSIDs and signal quality are forwarded. Discard AP addresses.
    for match in re.finditer(r"(?m)^[ \t]*SSID[ \t]*:[ \t]*(.+)$", interfaces):
        connected.add(match[1].strip())
    found = None
    for line in networks.splitlines():
        key, _, value = line.partition(":")
        if re.fullmatch(r"SSID\s+\d+", key.strip()):
            found = value.strip()
            if found:
                rows.setdefault(found, 0)
        elif found and key.strip().lower() in ("sinal", "signal", "señal", "segnale"):
            level = value.strip().rstrip("%")
            if level.isdigit():
                rows[found] = max(rows[found], min(100, int(level)))
    for name in connected:
        rows.setdefault(name, 0)
    if not rows and not re.search(r"\b0 (redes|networks?)\b", networks, re.I):
        raise ValueError("No Wi-Fi data")
    return [(name, level, name in connected) for name, level in rows.items()]


def scan():
    if shutil.which("netsh.exe"):
        return windows(output("netsh.exe", "wlan", "show", "networks", "mode=bssid"),
                       output("netsh.exe", "wlan", "show", "interfaces"))
    if shutil.which("nmcli"):
        rows = {}
        for line in output("nmcli", "-t", "-e", "no", "-f", "IN-USE,SIGNAL,SSID",
                           "device", "wifi", "list", "--rescan", "auto").splitlines():
            active, level, name = line.split(":", 2)
            if name:
                old, current = rows.get(name, (0, False))
                rows[name] = max(old, int(level)), current or active == "*"
        return [(name, level, active) for name, (level, active) in rows.items()]
    raise OSError("No host wireless provider")


def snapshot():
    try:
        rows = sorted(scan(), key=lambda row: (not row[2], -row[1]))
    except (OSError, subprocess.SubprocessError, ValueError):
        return b"YWN1!\n"
    data = bytearray(b"YWN1\n")
    for name, level, active in rows[:64]:
        encoded = "".join(c for c in name if c.isprintable()).encode("utf-8")
        if 0 < len(encoded) <= 96:
            data.extend(f"{int(active)} {level} ".encode() + encoded + b"\n")
    return bytes(data + b".\n")


def battery_snapshot():
    """Return charge and power source only, independently of the Wi-Fi scan."""
    try:
        if shutil.which("powershell.exe"):
            line = output("powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                          "Add-Type -AssemblyName System.Windows.Forms; "
                          "$p=[Windows.Forms.SystemInformation]::PowerStatus; "
                          "'{0} {1} {2}' -f [math]::Round($p.BatteryLifePercent*100),"
                          "[int]$p.PowerLineStatus,[int]$p.BatteryChargeStatus")
            level, source, flags = map(int, line.split())
            if flags == 255:
                return b"YBP!\n"
            if flags & 128:
                return b"YBP-\n"
            mode = 2 if flags & 8 else source if source in (0, 1) else 3
        else:
            cells = sorted(Path("/sys/class/power_supply").glob("BAT*/capacity"))
            if not cells:
                return b"YBP-\n"
            level = int(cells[0].read_text())
            state = cells[0].with_name("status").read_text().strip()
            mode = {"Charging": 2, "Discharging": 0, "Full": 1, "Not charging": 1}.get(state, 3)
        if 0 <= level <= 100:
            return f"YBP {level} {mode}\n".encode()
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return b"YBP!\n"


def main(cmd):
    if os.getenv("YASMIN_WIFI") == "0":
        os.execvp(cmd[0], cmd)
    # An inherited socket pair keeps this transport private to this QEMU process.
    host, guest = socket.socketpair()
    with host, guest:
        args = ["-chardev", f"socket,id=ywifi,fd={guest.fileno()}",
                "-serial", "chardev:ywifi", "-fw_cfg", "name=opt/yasmin/wifi,string=1"]
        vm = subprocess.Popen(cmd + args, pass_fds=(guest.fileno(),))
        guest.close()
        cache = {}
        tail = b""
        host.settimeout(0.5)
        try:
            while vm.poll() is None:
                try:
                    request = host.recv(512)
                except socket.timeout:
                    continue
                except ConnectionError:
                    break
                if not request:
                    break
                request = tail + request
                tail = request[-4:]
                for token, provider in ((b"YWN?\n", snapshot), (b"YBP?\n", battery_snapshot)):
                    if token not in request:
                        continue
                    last, data = cache.get(token, (float("-inf"), b""))
                    if time.monotonic() - last >= 2:
                        data = provider()
                        cache[token] = (time.monotonic(), data)
                    try:
                        host.sendall(data)
                    except (ConnectionError, socket.timeout):
                        return vm.wait()
            return vm.wait()
        finally:
            if vm.poll() is None:
                vm.terminate()
                vm.wait()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

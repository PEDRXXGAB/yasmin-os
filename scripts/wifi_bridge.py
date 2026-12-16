"""Local Wi-Fi, Bluetooth and battery inventory for Yasmin OS under QEMU."""
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import time

from bluetooth_audio import AudioBridge, WindowsOutput, powershell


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


def windows_bluetooth(action="scan", address="", timeout=12):
    script = Path(__file__).with_name("bluetooth_windows.ps1").read_text()
    proc = powershell(script.replace("__ACTION__", action).replace("__ADDRESS__", address),
                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        data, _ = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.communicate()
        raise
    if proc.returncode:
        raise OSError("Windows Bluetooth query failed")
    return json.loads(data.decode("utf-8-sig"))


def bluetooth_devices(scan=True):
    if shutil.which("powershell.exe"):
        data = windows_bluetooth("scan" if scan else "status")
        if not data["status"]:
            return "absent", {}
        return "windows", {row["id"]: row for row in data["devices"]}
    if shutil.which("bluetoothctl"):
        adapter = output("bluetoothctl", "show")
        if not re.search(r"(?m)^\s*Controller\s", adapter):
            return "absent", {}
        if not re.search(r"(?im)^\s*Powered:\s*yes\s*$", adapter):
            return "off", {}
        if scan:
            subprocess.run(["bluetoothctl", "--timeout", "4", "scan", "on"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=6, check=False)
        def listed(text):
            return {addr.replace(":", "").upper(): name for addr, name in
                    re.findall(r"(?im)^Device ([0-9a-f:]{17}) (.+)$", text)}
        devices = listed(output("bluetoothctl", "devices"))
        flags = {}
        for kind in ("Connected", "Paired"):
            try:
                flags[kind] = listed(output("bluetoothctl", "devices", kind))
            except subprocess.SubprocessError:
                flags[kind] = {}
        return "linux", {key: {"name":name, "connected":key in flags["Connected"],
                               "paired":key in flags["Paired"] or key in flags["Connected"]}
                         for key,name in devices.items()}
    return "absent", {}


class Bluetooth:
    def __init__(self, audio):
        self.audio = audio
        self.host = ""
        self.devices = {}

    def snapshot(self, scan=True, result=""):
        try:
            self.host, self.devices = bluetooth_devices(scan)
        except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
            self.devices = {}
            return b"YBT!\n"
        if self.host == "absent":
            return b"YBT-\n"
        if self.host == "off":
            return b"YBT0\n"
        data = bytearray(b"YBT W\n" if self.host == "windows" else b"YBT L\n")
        if result:
            data.extend(f"R {result}\n".encode())
        if self.audio:
            route = self.audio.selected
            if route and self.audio.failed:
                data.extend(b"R LOST\n")
            elif route:
                data.extend(f"A {route}\n".encode())
        for identity, row in sorted(self.devices.items(), key=lambda item: (not item[1]["connected"], item[1]["name"].casefold()))[:48]:
            if not re.fullmatch(r"[0-9A-F]{12}", identity):
                continue
            clean = "".join(c for c in row["name"] if c.isprintable()).strip()
            while len(clean.encode("utf-8")) > 90:
                clean = clean[:-1]
            if clean:
                data.extend(f"D {identity} {int(row['paired'])}{int(row['connected'])} ".encode() + clean.encode() + b"\n")
        return bytes(data + b".\n")

    def inventory(self):
        snapshot = self.snapshot()
        if snapshot[:6] not in (b"YBT W\n", b"YBT L\n"):
            return snapshot
        rows = []
        for line in snapshot.splitlines()[1:]:
            if line.startswith(b"D "):
                _, _, flags, name = line.split(b" ", 3)
                rows.append(flags[1:2] + b" " + name + b"\n")
        return snapshot[:6] + b"".join(rows) + b".\n"

    def execute(self, operation, identity=""):
        if operation != "default" and identity not in self.devices:
            return self.snapshot(False, "UNKNOWN")
        try:
            result = self.action(operation, identity)
        except subprocess.TimeoutExpired:
            result = "TIMEOUT"
        except (OSError, ValueError, KeyError, subprocess.SubprocessError):
            result = "FAILED"
        return self.snapshot(False, result)

    def action(self, operation, identity):
        if operation == "default":
            return "DEFAULT" if self.audio and self.audio.select("") else "NOAUDIO"
        row = self.devices[identity]
        if self.host == "windows":
            if operation == "pair":
                if row["paired"]:
                    return "PAIRED"
                return "PAIRED" if windows_bluetooth("pair", identity, timeout=50)["code"] == 0 else "PAIRFAILED"

            if not row["paired"]:
                return "UNPAIRED"
            if operation == "connect" and row["connected"]:
                return "CONNECTED"

            endpoints = windows_bluetooth("endpoints", identity)["endpoints"]
            if not endpoints:
                # Enable the remote A2DP sink profile on demand. Success alone
                # does not prove the endpoint is available or connected.
                windows_bluetooth("service", identity)
                time.sleep(.7)
                endpoints = windows_bluetooth("endpoints", identity)["endpoints"]
            for endpoint in endpoints:
                if operation == "output":
                    if self.audio and self.audio.select(identity, endpoint):
                        return "OUTPUT"
                else:
                    try:
                        probe = WindowsOutput(endpoint)
                        try:
                            probe.write(bytes(7680))
                        finally:
                            probe.close()
                        _, devices = bluetooth_devices(False)
                        if devices.get(identity, {}).get("connected"):
                            return "CONNECTED"
                    except OSError:
                        continue
            return "NOOUTPUT" if operation == "output" else "CONNECTFAILED"

        address = ":".join(identity[i:i+2] for i in range(0, 12, 2))
        if operation in ("pair", "connect"):
            if operation == "pair" and row["paired"]:
                return "PAIRED"
            subprocess.run(["bluetoothctl", "--timeout", "40", operation, address],
                                  capture_output=True, timeout=44)
            detail = output("bluetoothctl", "info", address)
            field = "Paired" if operation == "pair" else "Connected"
            if re.search(rf"(?im)^\s*{field}:\s*yes\s*$", detail):
                return "PAIRED" if operation == "pair" else "CONNECTED"
            return "PAIRFAILED" if operation == "pair" else "CONNECTFAILED"
        if not row["connected"]:
            return "NOTCONNECTED"
        if self.audio and shutil.which("pactl"):
            marker = address.replace(":", "_").upper()
            for sink in json.loads(output("pactl", "-f", "json", "list", "sinks")):
                if sink["name"].upper().startswith("BLUEZ_OUTPUT." + marker + ".") and self.audio.select(identity, sink["name"]):
                    return "OUTPUT"
        return "NOOUTPUT"


def main(cmd):
    route_audio = cmd and cmd[0] == "--audio"
    if route_audio:
        cmd = cmd[1:]
    disabled = os.getenv("YASMIN_WIFI") == "0"
    audio = None
    if route_audio and not disabled:
        try:
            audio = AudioBridge()
        except OSError:
            pass
    if route_audio:
        if audio:
            cmd = cmd + audio.qemu_args()
        elif os.getenv("PULSE_SERVER"):
            cmd = cmd + ["-audiodev", "pa,id=yasmin_audio", "-device", "AC97,audiodev=yasmin_audio"]
        else:
            cmd = cmd + ["-device", "AC97"]
    if disabled:
        os.execvp(cmd[0], cmd)
    try:
        return run_bridge(cmd, Bluetooth(audio))
    finally:
        if audio:
            audio.close()


def run_bridge(cmd, bluetooth):
    host, guest = socket.socketpair()
    with host, guest:
        args = ["-chardev", f"socket,id=ywifi,fd={guest.fileno()}",
                "-serial", "chardev:ywifi", "-fw_cfg", "name=opt/yasmin/wifi,string=1"]
        vm = subprocess.Popen(cmd + args, pass_fds=(guest.fileno(),))
        guest.close()
        cache = {}
        pending = b""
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
                pending += request
                lines = pending.split(b"\n")
                pending = lines.pop()
                if len(pending) > 128:
                    pending = b""
                for line in lines:
                    provider = {b"YWN?": snapshot, b"YBP?": battery_snapshot, b"YBT?": bluetooth.inventory, b"YBT2?": bluetooth.snapshot}.get(line)
                    if provider is not None:
                        last, data = cache.get(line, (float("-inf"), b""))
                        if time.monotonic() - last >= 2:
                            data = provider()
                            cache[line] = (time.monotonic(), data)
                    elif line == b"YBT default":
                        cache.pop(b"YBT2?", None)
                        data = bluetooth.execute("default")
                    else:
                        action = re.fullmatch(rb"YBT (pair|connect|output) ([0-9A-F]{12})", line)
                        if action is None:
                            continue
                        cache.pop(b"YBT2?", None)
                        data = bluetooth.execute(action[1].decode(), action[2].decode())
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

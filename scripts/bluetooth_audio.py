"""Route the VM's 48 kHz stereo PCM stream without changing the host default."""
import base64
import ctypes as C
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import tempfile
import threading
import time


def powershell(script, **kwargs):
    data = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    return subprocess.Popen(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", data],
        **kwargs,
    )


class WindowsOutput:
    def __init__(self, endpoint=""):
        if endpoint and not re.fullmatch(r"[\w{}.:-]{1,256}", endpoint, re.ASCII):
            raise ValueError("invalid endpoint")
        script = Path(__file__).with_name("bluetooth_audio.ps1").read_text()
        self.proc = powershell(script.replace("__ENDPOINT__", endpoint), stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0)
        result = queue.Queue(1)
        threading.Thread(target=lambda: result.put(self.proc.stdout.readline()), daemon=True).start()
        try:
            if result.get(timeout=12).strip() != b"READY":
                raise OSError("Windows audio endpoint unavailable")
        except (OSError, queue.Empty):
            self.close()
            raise OSError("Windows audio endpoint unavailable") from None

    def write(self, block):
        view = memoryview(block)
        while view:
            n = self.proc.stdin.write(view)
            if not n:
                raise OSError("Windows audio pipe closed")
            view = view[n:]

    def close(self):
        self.proc.stdin.close()
        try:
            self.proc.wait(timeout=1)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
        self.proc.stdout.close()


class PulseOutput:
    class Format(C.Structure):
        _fields_ = [("format", C.c_int), ("rate", C.c_uint32), ("channels", C.c_uint8)]

    def __init__(self, sink=""):
        api = C.CDLL("libpulse-simple.so.0")
        api.pa_simple_new.restype = C.c_void_p
        api.pa_simple_new.argtypes = [C.c_char_p, C.c_char_p, C.c_int, C.c_char_p,
                                     C.c_char_p, C.POINTER(self.Format), C.c_void_p,
                                     C.c_void_p, C.POINTER(C.c_int)]
        api.pa_simple_write.argtypes = [C.c_void_p, C.c_char_p, C.c_size_t, C.POINTER(C.c_int)]
        api.pa_simple_free.argtypes = [C.c_void_p]
        error = C.c_int()
        self.stream = api.pa_simple_new(None, b"Yasmin OS", 1, sink.encode() if sink else None,
                                      b"Saida do Yasmin OS", C.byref(self.Format(3,48000,2)),
                                      None,None,C.byref(error))
        if not self.stream:
            raise OSError(f"PulseAudio: {error.value}")
        self.api = api

    def write(self, block):
        if self.api.pa_simple_write(self.stream, block, len(block), None) < 0:
            raise OSError("PulseAudio stream lost")

    def close(self):
        self.api.pa_simple_free(self.stream)


class AudioBridge:
    """The FIFO reader stays independent of Windows or PulseAudio backpressure."""
    def __init__(self):
        self.windows = bool(shutil.which("powershell.exe"))
        self.provider = WindowsOutput if self.windows else PulseOutput
        if not self.windows:
            C.CDLL("libpulse-simple.so.0")
        self.workspace = tempfile.TemporaryDirectory(prefix="yasmin-audio-")
        self.fifo = Path(self.workspace.name) / "pcm.wav"
        os.mkfifo(self.fifo, 0o600)
        self.reader = os.open(self.fifo, os.O_RDWR | os.O_NONBLOCK)
        self.blocks = queue.Queue(24)
        self.lock = threading.Lock()
        self.current = None
        self.endpoint = ""
        self.selected = ""
        self.failed = False
        self.stop = threading.Event()
        self.reader_thread = threading.Thread(target=self.read,daemon=True)
        self.writer_thread = threading.Thread(target=self.play,daemon=True)
        self.reader_thread.start()
        self.writer_thread.start()

    def qemu_args(self):
        return ["-audiodev", f"wav,id=yasmin_audio,path={self.fifo},out.frequency=48000,out.channels=2,out.format=s16",
                "-device", "AC97,audiodev=yasmin_audio"]

    def read(self):
        # QEMU's WAV backend writes one PCM WAV header then raw frames.
        header = bytearray()
        valid = True
        while not self.stop.is_set():
            try:
                data = os.read(self.reader, 8192)
            except BlockingIOError:
                self.stop.wait(.008)
                continue
            except OSError:
                return
            if len(header) < 44:
                take = min(44-len(header), len(data))
                header.extend(data[:take])
                data = data[take:]
                if len(header) == 44 and (header[:4] != b"RIFF" or header[36:40] != b"data"):
                    self.failed = True
                    valid = False
            if data and valid:
                try:
                    self.blocks.put_nowait(data)
                except queue.Full:
                    try:
                        self.blocks.get_nowait()
                    except queue.Empty:
                        pass
                    self.blocks.put_nowait(data)

    def play(self):
        while not self.stop.is_set():
            try:
                data = self.blocks.get(timeout=.1)
            except queue.Empty:
                continue
            with self.lock:
                if self.stop.is_set() or self.failed:
                    continue
                try:
                    if self.current is None:
                        self.current = self.provider(self.endpoint)
                    self.current.write(data)
                except OSError:
                    if self.current is not None:
                        self.current.close()
                    self.current = None
                    self.failed = True

    def select(self, identity, endpoint=""):
        # Open the candidate first, so a failed switch preserves the current route.
        try:
            target = self.provider(endpoint)
        except (OSError, ValueError):
            return False
        with self.lock:
            if self.current is not None:
                self.current.close()
            self.current = target
            self.endpoint = endpoint
            self.selected = identity
            self.failed = False
            while not self.blocks.empty():
                try:
                    self.blocks.get_nowait()
                except queue.Empty:
                    break
        return True

    def close(self):
        self.stop.set()
        self.reader_thread.join(timeout=1)
        os.close(self.reader)
        self.writer_thread.join(timeout=2)
        if not self.writer_thread.is_alive() and self.current is not None:
            self.current.close()
        self.workspace.cleanup()

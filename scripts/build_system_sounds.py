"""Generate the original Yasmin OS system sounds using the Python standard library."""
from math import exp, pi, sin
from pathlib import Path
from struct import pack
import wave

RATE = 24000
OUT = Path(__file__).resolve().parents[1] / "kernel" / "assets" / "sounds"
# Each event defines its length and notes (start, pitch in Hz, gain).
EVENTS = {
    "start": (.66, [(0, 349.23, .15), (.048, 523.25, .17), (.14, 698.46, .17), (.23, 880, .13)]),
    "notice": (.38, [(0, 659.25, .20), (.083, 987.77, .13)]),
    "confirm": (.26, [(0, 523.25, .15), (.062, 783.99, .17)]),
    "warning": (.42, [(0, 440, .18), (.108, 329.63, .20), (.119, 587.33, .09)]),
    "alarm": (.57, [(0, 587.33, .19), (.105, 880, .18), (.24, 587.33, .19), (.345, 880, .18)]),
    "exit": (.62, [(0, 783.99, .14), (.115, 587.33, .17), (.24, 392, .20)]),
}


def voice(t, freq):
    if t < 0:
        return 0
    attack = min(1, t / .014)
    p = 2 * pi * freq * t
    return attack * (
        .68 * sin(p) * exp(-8 * t)
        + .21 * sin(2 * p) * exp(-17 * t)
        + .07 * sin(3.01 * p) * exp(-24 * t)
        + .04 * sin(4.2 * p) * exp(-33 * t)
    )


OUT.mkdir(parents=True, exist_ok=True)
for name, (duration, notes) in EVENTS.items():
    frames = bytearray()
    for frame in range(round(duration * RATE)):
        t = frame / RATE
        tail = min(1, (duration - t) / .068)
        dry = sum(gain * voice(t - start, freq) for start, freq, gain in notes)
        room = sum(gain * voice(t - start - .055, freq) for start, freq, gain in notes)
        frames.extend(pack("<h", round(tail * (dry + .14 * room) * 32767)))
    with wave.open(str(OUT / f"{name}.wav"), "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        wav.writeframes(frames)

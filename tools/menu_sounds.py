"""The sounds of the menu, made here from nothing but sines and noise: python tools/menu_sounds.py (writes ui/sounds/*.wav)."""
import pathlib
import wave

import numpy as np

RATE = 44100
rng = np.random.default_rng(1996)  # the same files every time


def clock(seconds):
    return np.arange(int(RATE * seconds)) / RATE


def noise(t, low, high):
    """Noise between two frequencies."""
    f = np.fft.rfft(rng.standard_normal(len(t)))
    hz = np.fft.rfftfreq(len(t), 1 / RATE)
    out = np.fft.irfft(f * np.exp(-((low / np.maximum(hz, 1)) ** 4)) * np.exp(-((hz / high) ** 4)), len(t))
    return out / np.abs(out).max()


def metal(t, base, decay):
    """A struck plate: partials that are not multiples of each other, the high ones shorter."""
    return sum(np.sin(2 * np.pi * base * k * t) * np.exp(-t * decay * (1 + k / 3)) / (1 + i) for i, k in enumerate((1, 1.51, 2.37, 3.42, 4.79)))


def thump(t, start, end, decay):
    """A low hit whose pitch falls."""
    hz = end + (start - end) * np.exp(-t * 28)
    return np.sin(2 * np.pi * np.cumsum(hz) / RATE) * np.exp(-t * decay)


def at(t, delay, sound):
    """The sound, begun later."""
    n = int(RATE * delay)
    return np.concatenate([np.zeros(n), sound(t[: len(t) - n])])


def hover():
    t = clock(0.05)
    return noise(t, 2500, 7000) * np.exp(-t * 160) * 0.5 + np.sin(2 * np.pi * 1900 * t) * np.exp(-t * 130) * 0.5, 0.16


def click():
    t = clock(0.16)
    return thump(t, 320, 95, 38) + metal(t, 940, 55) * 0.35 + noise(t, 1500, 8000) * np.exp(-t * 220) * 0.6, 0.5


def page():
    t = clock(0.26)
    air = noise(t, 500, 4500) * np.sin(np.pi * np.minimum(t / 0.2, 1)) ** 2
    return air * 0.45 + at(t, 0.05, lambda s: thump(s, 210, 62, 22)) + at(t, 0.05, lambda s: metal(s, 610, 34)) * 0.25, 0.5


def back():
    t = clock(0.2)
    return thump(t, 180, 70, 26) + noise(t, 300, 2200) * np.exp(-t * 45) * 0.4, 0.4


def found():
    """Three rising strikes, the last one left to ring: it has to be heard over a match."""
    t = clock(1.5)
    return sum(at(t, d, lambda s, b=b, k=k: metal(s, b, k) + thump(s, 260, 80, 16) * 0.8) for d, b, k in ((0, 392, 9), (0.16, 523.25, 9), (0.32, 784, 3.2))), 0.85


def enter():
    """Air drawn in, then the gate shuts behind you."""
    t = clock(1.7)
    rise = noise(t, 200, 2600) * np.clip(t / 0.42, 0, 1) ** 3 * (t < 0.42)
    hit = at(t, 0.42, lambda s: thump(s, 190, 41, 3.6) * 1.3 + metal(s, 147, 4.5) * 0.45 + noise(s, 60, 1800) * np.exp(-s * 11) * 0.7)
    return rise * 0.5 + hit, 0.8


out = pathlib.Path(__file__).resolve().parent.parent / "ui" / "sounds"
out.mkdir(exist_ok=True)
for make in (hover, click, page, back, found, enter):
    sound, peak = make()
    edge = np.minimum(1, np.minimum(np.arange(len(sound)) / 40, np.arange(len(sound))[::-1] / 400))  # no click at either end
    sound = np.tanh(sound / np.abs(sound).max() * 1.4) * edge
    sound *= peak / np.abs(sound).max()
    with wave.open(str(out / f"{make.__name__}.wav"), "wb") as f:
        f.setparams((1, 2, RATE, 0, "NONE", ""))
        f.writeframes((sound * 32767).astype("<i2").tobytes())
    print(f"{make.__name__}: {len(sound) / RATE:.2f} s, peak {np.abs(sound).max():.2f}, rms {np.sqrt((sound ** 2).mean()):.3f}")

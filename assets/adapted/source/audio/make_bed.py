"""Synthesise the restrained music bed for the adapted Stet promo.

No sample library or model is required: the bed is a slow four-chord ambient
piece built from sine/triangle partials, a soft sub, sparse plucks and a short
synthetic room. It is deliberately quiet and sparse so the UI sounds and the
copy carry the film.

Run from the repository root:
    python assets/adapted/source/audio/make_bed.py
"""
from __future__ import annotations

from pathlib import Path

import numpy as np
from scipy import signal
from scipy.io import wavfile

ROOT = Path(__file__).resolve().parents[4]
OUT = ROOT / "assets" / "adapted" / "source" / "promo" / "assets" / "audio" / "bgm" / "bed.wav"
SR = 48_000
DUR = 36.933
N = int(round(SR * DUR))
rng = np.random.default_rng(20261028)

# A minor 9 -> F major 7 -> C major 9 -> G6, then home to A minor 9.
CHORDS = [
    (0.0, 8.4, [110.00, 164.81, 261.63, 329.63, 493.88]),   # A2 E3 C4 E4 B4
    (8.4, 16.8, [87.31, 130.81, 220.00, 261.63, 329.63]),   # F2 C3 A3 C4 E4
    (16.8, 25.2, [130.81, 196.00, 261.63, 329.63, 392.00]), # C3 G3 C4 E4 G4
    (25.2, 33.6, [98.00, 146.83, 196.00, 246.94, 329.63]),  # G2 D3 G3 B3 E4
    (33.6, 37.4, [110.00, 164.81, 261.63, 329.63, 493.88]), # A minor 9
]


def env_ad(n: int, attack: float, release: float, sr: int = SR) -> np.ndarray:
    a = max(1, int(attack * sr))
    r = max(1, int(release * sr))
    e = np.ones(n, dtype=np.float64)
    a = min(a, n)
    e[:a] = np.linspace(0.0, 1.0, a) ** 1.7
    if r < n:
        e[-r:] *= np.linspace(1.0, 0.0, r) ** 1.4
    return e


def smooth_noise(n: int, cutoff: float, sr: int = SR) -> np.ndarray:
    noise = rng.standard_normal(n)
    b, a = signal.butter(2, cutoff / (sr / 2), btype="low")
    return signal.lfilter(b, a, noise)


def pad_chord(start: float, end: float, notes: list[float]) -> np.ndarray:
    n = int((end - start) * SR)
    t = np.arange(n) / SR
    out = np.zeros((n, 2), dtype=np.float64)
    for i, f in enumerate(notes):
        # Two slightly detuned voices per note; the pair widens without chorus.
        for side, detune in ((-1, -0.0016), (1, 0.0016)):
            vib = 0.0012 * np.sin(2 * np.pi * (0.11 + 0.017 * i) * t + i)
            phase = 2 * np.pi * f * (1 + detune) * t + vib
            voice = np.sin(phase) + 0.20 * np.sin(2 * phase) + 0.06 * np.sin(3 * phase)
            voice *= 0.22 / (1.0 + 0.16 * i)
            out[:, 0 if side < 0 else 1] += voice
    # Slow breathing and a long, soft envelope.
    breath = 0.90 + 0.10 * np.sin(2 * np.pi * 0.055 * t - 1.2)
    out *= breath[:, None]
    out *= env_ad(n, attack=2.6, release=3.4)[:, None]
    return out


def pluck(start: float, freq: float, gain: float, pan: float) -> np.ndarray:
    dur = 4.6
    n = int(dur * SR)
    t = np.arange(n) / SR
    voice = (
        np.sin(2 * np.pi * freq * t)
        + 0.34 * np.sin(2 * np.pi * freq * 2.002 * t)
        + 0.13 * np.sin(2 * np.pi * freq * 3.001 * t)
        + 0.05 * np.sin(2 * np.pi * freq * 4.003 * t)
    )
    decay = np.exp(-t / 1.35) * (1.0 - np.exp(-t / 0.012))
    voice *= decay * gain
    out = np.zeros((n, 2), dtype=np.float64)
    left = np.sqrt(0.5 * (1.0 - pan))
    right = np.sqrt(0.5 * (1.0 + pan))
    out[:, 0] = voice * left
    out[:, 1] = voice * right
    return out


def add_at(dst: np.ndarray, src: np.ndarray, start: float):
    i = int(round(start * SR))
    j = min(len(dst), i + len(src))
    if i >= len(dst):
        return
    dst[i:j] += src[: j - i]


def make_room(seconds: float = 2.6) -> np.ndarray:
    n = int(seconds * SR)
    t = np.arange(n) / SR
    # Decorrelated, darkening tail. Early reflections stay sparse.
    tail = rng.standard_normal((n, 2)) * np.exp(-t / 0.62)[:, None]
    b, a = signal.butter(2, 4200 / (SR / 2), btype="low")
    tail = signal.lfilter(b, a, tail, axis=0)
    for delay, gain in ((0.037, 0.20), (0.061, 0.14), (0.089, 0.10), (0.127, 0.07)):
        k = int(delay * SR)
        tail[k:] += tail[:-k] * gain
    return tail / np.max(np.abs(tail)) * 0.55


def main():
    mix = np.zeros((N, 2), dtype=np.float64)

    # Pad.
    for start, end, notes in CHORDS:
        add_at(mix, pad_chord(start, min(end, DUR + 1.0), notes), start)

    # Soft sub, one root per chord, very low level.
    for start, end, notes in CHORDS:
        n = int((min(end, DUR) - start) * SR)
        t = np.arange(n) / SR
        sub = np.sin(2 * np.pi * notes[0] / 2 * t) * 0.055
        sub *= env_ad(n, 3.0, 3.6)
        add_at(mix, np.column_stack([sub, sub]), start)

    # Sparse high plucks: one note per two bars, never on the cut.
    plucks = [
        (2.2, 659.25, 0.085, -0.35), (6.4, 493.88, 0.055, 0.30),
        (10.6, 523.25, 0.075, 0.25), (14.8, 659.25, 0.050, -0.30),
        (19.0, 783.99, 0.065, 0.35), (23.2, 523.25, 0.045, -0.25),
        (27.4, 587.33, 0.070, 0.30), (31.6, 493.88, 0.048, -0.35),
        (34.8, 659.25, 0.040, 0.20),
    ]
    for start, f, g, pan in plucks:
        add_at(mix, pluck(start, f, g, pan), start)

    # Air: filtered noise, slowly breathing, just above the noise floor.
    air = smooth_noise(N, 2800) * 0.0032
    air = air * (0.65 + 0.35 * np.sin(2 * np.pi * 0.043 * np.arange(N) / SR))
    mix += np.column_stack([air, np.roll(air, 977)])

    # Room.
    room = make_room()
    wet = np.zeros_like(mix)
    for ch in range(2):
        wet[:, ch] = signal.fftconvolve(mix[:, ch], room[:, ch], mode="full")[:N]
    mix = mix * 0.78 + wet * 0.34

    # Gentle high-shelf lift is unnecessary; keep the top soft.
    b, a = signal.butter(2, 9000 / (SR / 2), btype="low")
    mix = signal.lfilter(b, a, mix, axis=0)

    # Fade in/out and a final peak normalisation.
    fade_in = int(1.8 * SR)
    fade_out = int(4.2 * SR)
    mix[:fade_in] *= np.linspace(0.0, 1.0, fade_in)[:, None] ** 1.5
    mix[-fade_out:] *= np.linspace(1.0, 0.0, fade_out)[:, None] ** 1.3
    mix -= np.mean(mix, axis=0, keepdims=True)
    peak = float(np.max(np.abs(mix)))
    mix = mix / peak * 0.40  # about -8 dBFS peak; the mix stage lowers it further
    stereo = np.clip(mix, -1.0, 1.0)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    wavfile.write(OUT, SR, (stereo * 32767).astype(np.int16))
    rms = 20 * np.log10(np.sqrt(np.mean(stereo ** 2)) + 1e-12)
    print(f"{OUT}  {DUR:.3f}s  peak {20*np.log10(peak*0.40):.1f} dBFS  rms {rms:.1f} dBFS")


if __name__ == "__main__":
    main()

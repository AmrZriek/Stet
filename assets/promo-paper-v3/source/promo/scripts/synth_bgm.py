#!/usr/bin/env python
"""
Pristine Ambient Synthesizer for the Stet paper promo (36.923 s loop).

Regenerated for take 3: only the six chime times changed (15.35 -> 15.85,
23.15 -> 20.95, 27.55 -> 26.55); pads, sub, kick, limiter and gain are untouched.

Design Principles:
  - 100% Pure Tone Generation (Pure Sine + Warm Triangle, ZERO Noise Generators)
  - Ultra-smooth Raised-Cosine ADSR Envelopes (No clicks, pops, or harsh transients)
  - Silky Ambient Lo-Fi Synth Pads + Soft Sub Bass Pulse
  - Crystalline Bell Chime Accents at Scene Transitions
  - Strict Gain Staging: Master Normalized to Peak -4.0 dB with Soft Limiter (Zero Clipping)
"""

import numpy as np
import wave
import os

SR = 44100
DUR = 36.923077
N = int(round(SR * DUR))
BPM = 104.0
BEAT = 60.0 / BPM              # 0.576923 s
BAR = 4.0 * BEAT               # 2.307692 s
NBARS = 16                     # 16 bars @ 104 BPM
T = np.arange(N, dtype=np.float64) / SR

# Chord progression mapping across 16 bars
def bar_chord(b):
    if b < 4: return "Am"
    if b < 8: return "F"
    if b < 12: return "C"
    return "G"

# Rich extended voicings (Hz)
VOICINGS = {
    "Am": [110.00, 130.81, 164.81, 196.00, 246.94],   # A2 C3 E3 G3 B3 (Am9)
    "F":  [87.31, 110.00, 130.81, 164.81, 220.00],    # F2 A2 C3 E3 A3 (Fmaj7)
    "C":  [130.81, 164.81, 196.00, 246.94, 293.66],   # C3 E3 G3 B3 D4 (Cmaj9)
    "G":  [98.00, 123.47, 146.83, 164.81, 246.94],    # G2 B2 D3 E3 B3 (G6)
}
SUB_ROOT = {"Am": 55.00, "F": 43.65, "C": 65.41, "G": 49.00}

# Smooth raised-cosine window helper
def raised_cos_window(length, attack_fraction=0.1, release_fraction=0.15):
    w = np.ones(length, dtype=np.float64)
    att_len = int(round(length * attack_fraction))
    rel_len = int(round(length * release_fraction))
    if att_len > 0:
        w[:att_len] = 0.5 * (1.0 - np.cos(np.pi * np.linspace(0, 1, att_len)))
    if rel_len > 0:
        w[-rel_len:] = 0.5 * (1.0 + np.cos(np.pi * np.linspace(0, 1, rel_len)))
    return w

# Triangle wave generator (pure, harmonics decay as 1/h^2)
def tri_wave(freq, t, phase=0.0):
    sig = np.zeros_like(t)
    for h in range(1, 8, 2):
        amp = (1.0 / (h * h)) * ((-1) ** ((h - 1) // 2))
        sig += amp * np.sin(2.0 * np.pi * freq * h * t + phase)
    return sig * (8.0 / (np.pi * np.pi))

def main():
    print("Synthesizing Pristine Ambient BGM track (Zero Clipping, 100% Pure Tone)...")
    
    sig_L = np.zeros(N, dtype=np.float64)
    sig_R = np.zeros(N, dtype=np.float64)

    # 1. Warm Ambient Synth Pads (Smooth Chord Transitions)
    chord_starts = [(0.0, "Am"), (4.0 * BAR, "F"), (8.0 * BAR, "C"), (12.0 * BAR, "G")]
    
    for s, (start_sec, chord) in enumerate(chord_starts):
        end_sec = (chord_starts[s + 1][0] if s + 1 < len(chord_starts) else DUR)
        dur_sec = end_sec - start_sec
        start_idx = int(round(start_sec * SR))
        seg_len = int(round(dur_sec * SR))
        
        t_seg = np.linspace(0, dur_sec, seg_len, endpoint=False)
        w_env = raised_cos_window(seg_len, attack_fraction=0.12, release_fraction=0.18)
        
        freqs = VOICINGS[chord]
        pad_L_seg = np.zeros(seg_len, dtype=np.float64)
        pad_R_seg = np.zeros(seg_len, dtype=np.float64)
        
        for k, f in enumerate(freqs):
            # Subtle stereo detune (+/- 1.2 cents)
            f_L = f * 1.0007
            f_R = f * 0.9993
            
            # Blend sine and triangle for silky warm tone
            tone_L = 0.7 * np.sin(2.0 * np.pi * f_L * t_seg) + 0.3 * tri_wave(f_L, t_seg)
            tone_R = 0.7 * np.sin(2.0 * np.pi * f_R * t_seg) + 0.3 * tri_wave(f_R, t_seg)
            
            # Lower higher notes slightly for balanced frequency spectrum
            amp_k = 0.12 / (1.0 + 0.15 * k)
            pad_L_seg += tone_L * amp_k
            pad_R_seg += tone_R * amp_k
        
        end_idx = min(start_idx + seg_len, N)
        actual_len = end_idx - start_idx
        sig_L[start_idx:end_idx] += (pad_L_seg * w_env)[:actual_len]
        sig_R[start_idx:end_idx] += (pad_R_seg * w_env)[:actual_len]

    # 2. Gentle Sub Bass Pulse (Mono -> Center)
    sub = np.zeros(N, dtype=np.float64)
    for b in range(NBARS):
        start_sec = b * BAR
        note_freq = SUB_ROOT[bar_chord(b)]
        t_b = np.linspace(0, BAR, int(round(BAR * SR)), endpoint=False)
        seg_len = t_b.size
        
        w_sub = raised_cos_window(seg_len, attack_fraction=0.08, release_fraction=0.2)
        sub_sig = w_sub * 0.14 * np.sin(2.0 * np.pi * note_freq * t_b)
        
        start_idx = int(round(start_sec * SR))
        end_idx = min(start_idx + seg_len, N)
        actual_len = end_idx - start_idx
        sub[start_idx:end_idx] += sub_sig[:actual_len]

    # 3. Soft Heartbeat Sub Kick (Beats)
    kick = np.zeros(N, dtype=np.float64)
    nb = int(round(DUR / BEAT))
    for i in range(nb):
        t0 = i * BEAT
        tl = int(round(0.12 * SR))
        t_k = np.linspace(0, 0.12, tl, endpoint=False)
        
        # Smooth pitch drop 52Hz -> 36Hz
        freq = 52.0 * np.exp(-t_k * 20.0) + 36.0
        phase = 2.0 * np.pi * np.cumsum(freq) / SR
        env_k = np.sin(np.pi * np.clip(t_k / 0.12, 0, 1)) * np.exp(-t_k * 25.0)
        kick_sig = env_k * 0.10 * np.sin(phase)
        
        k_idx = int(round(t0 * SR))
        end_k = min(k_idx + tl, N)
        actual_k = end_k - k_idx
        kick[k_idx:end_k] += kick_sig[:actual_k]

    # 4. Crystalline Transition Bell Chimes (Gentle UI Cues)
    chimes_L = np.zeros(N, dtype=np.float64)
    chimes_R = np.zeros(N, dtype=np.float64)
    transitions = [3.55, 7.95, 15.85, 20.95, 26.55, 31.95]
    chime_freqs = [880.0, 1046.5, 1318.5, 1567.98]  # A5, C6, E6, G6
    
    for t_trans in transitions:
        c_idx = int(round(t_trans * SR))
        dur_c = int(round(0.8 * SR))
        t_c = np.linspace(0, 0.8, dur_c, endpoint=False)
        
        for k, f in enumerate(chime_freqs):
            env_c = np.exp(-t_c * (6.0 + k * 2.0)) * (1.0 - np.exp(-t_c * 50.0))
            chime_L = 0.02 * env_c * np.sin(2.0 * np.pi * f * t_c)
            chime_R = 0.02 * env_c * np.sin(2.0 * np.pi * f * 1.002 * t_c)
            
            offset_k = int(round(k * 0.04 * SR))
            start_pos = c_idx + offset_k
            end_pos = min(start_pos + dur_c, N)
            actual_c = end_pos - start_pos
            if actual_c > 0:
                chimes_L[start_pos:end_pos] += chime_L[:actual_c]
                chimes_R[start_pos:end_pos] += chime_R[:actual_c]

    # Assemble Stereo Master Track
    master_L = sig_L + sub + kick + chimes_L
    master_R = sig_R + sub + kick + chimes_R

    # Soft safety limiter: y = x / sqrt(1 + x^2)
    master_L = master_L / np.sqrt(1.0 + master_L ** 2.0)
    master_R = master_R / np.sqrt(1.0 + master_R ** 2.0)

    # Master Peak Normalization to strict -4.0 dB ceiling (0.6309 amplitude)
    target_peak = 10.0 ** (-4.0 / 20.0)
    max_peak = max(np.max(np.abs(master_L)), np.max(np.abs(master_R)))
    if max_peak > 0:
        master_L = master_L * (target_peak / max_peak)
        master_R = master_R * (target_peak / max_peak)

    # Compute & Print Audio Health Metrics
    rms_L = np.sqrt(np.mean(master_L ** 2.0))
    rms_R = np.sqrt(np.mean(master_R ** 2.0))
    final_peak_L = np.max(np.abs(master_L))
    final_peak_R = np.max(np.abs(master_R))
    
    print(f"Audio Health Check:")
    print(f"  Peak L / R: {final_peak_L:.4f} / {final_peak_R:.4f} (Max target: {target_peak:.4f})")
    print(f"  RMS  L / R: {rms_L:.4f} / {rms_R:.4f}")
    print(f"  Clipping Count: {np.sum(np.abs(master_L) >= 0.99) + np.sum(np.abs(master_R) >= 0.99)}")

    # Convert to 16-bit PCM WAV
    L_pcm = np.int16(np.clip(master_L * 32767.0, -32768, 32767))
    R_pcm = np.int16(np.clip(master_R * 32767.0, -32768, 32767))
    stereo = np.empty((N, 2), dtype=np.int16)
    stereo[:, 0] = L_pcm
    stereo[:, 1] = R_pcm

    out_path = os.path.join(os.path.dirname(__file__), "..", "assets", "bgm.wav")
    out_path = os.path.abspath(out_path)
    with wave.open(out_path, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(stereo.tobytes())

    print(f"Successfully generated pristine audio bed: {out_path}")

if __name__ == "__main__":
    main()

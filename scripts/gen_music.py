#!/usr/bin/env python3
"""Генерация фоновой музыки для Rounds 3D: два бесшовных лупа, синтез + ffmpeg->mp3.

lobby.mp3  — спокойный синтвейв (100 BPM, Am F C G)
battle.mp3 — драйвовый боевой (128 BPM, арпеджио)
"""
import math
import os
import subprocess
import wave

import numpy as np

SR = 44100
OUT = os.path.join(os.path.dirname(__file__), "..", "www", "music")


def saw(freq, n, harmonics=12):
    t = np.arange(n) / SR
    w = np.zeros(n)
    for k in range(1, harmonics + 1):
        w += np.sin(2 * np.pi * freq * k * t) / k
    return w * (2.0 / np.pi)


def square(freq, n, harmonics=9):
    t = np.arange(n) / SR
    w = np.zeros(n)
    for k in range(1, harmonics, 2):
        w += np.sin(2 * np.pi * freq * k * t) / k
    return w * (4.0 / np.pi)


def env(n, attack=0.005, decay=0.3, sustain=0.7, release=0.08, dur=None):
    """OG-like: attack -> exp decay to sustain -> release."""
    t = np.arange(n) / SR
    e = np.minimum(t / attack, 1.0)
    e = e * (sustain + (1 - sustain) * np.exp(-t / decay))
    rel_start = n - int(release * SR)
    if rel_start > 0:
        ramp = np.linspace(1.0, 0.0, n - rel_start)
        e[rel_start:] *= ramp
    return e


def kick(buf, at, vol=0.9):
    n = int(0.16 * SR)
    t = np.arange(n) / SR
    f = 45 + 120 * np.exp(-t / 0.03)
    phase = 2 * np.pi * np.cumsum(f) / SR
    s = np.sin(phase) * np.exp(-t / 0.07) * vol
    i = int(at * SR)
    buf[i:i + n, 0] += s
    buf[i:i + n, 1] += s


def snare(buf, at, vol=0.35):
    n = int(0.14 * SR)
    t = np.arange(n) / SR
    noise = np.random.uniform(-1, 1, n)
    s = noise * np.exp(-t / 0.05) * vol
    s += np.sin(2 * np.pi * 190 * t) * np.exp(-t / 0.04) * vol * 0.6
    i = int(at * SR)
    buf[i:i + n, 0] += s * 0.9
    buf[i:i + n, 1] += s


def hat(buf, at, vol=0.12, open_=False):
    n = int((0.12 if open_ else 0.035) * SR)
    t = np.arange(n) / SR
    noise = np.random.uniform(-1, 1, n)
    hp = np.diff(noise, prepend=0.0)  # простой ФВЧ
    s = hp * np.exp(-t / (0.06 if open_ else 0.015)) * vol
    i = int(at * SR)
    buf[i:i + n, 0] += s * 0.8
    buf[i:i + n, 1] += s


def add(buf, at, sig, vol=0.5, pan=0.0):
    i = int(at * SR)
    n = min(len(sig), len(buf) - i)
    if n <= 0:
        return
    l = vol * (1 - max(pan, 0))
    r = vol * (1 + min(pan, 0))
    buf[i:i + n, 0] += sig[:n] * l
    buf[i:i + n, 1] += sig[:n] * r


def chord_pad(buf, at, freqs, dur, vol=0.16):
    n = int((dur + 0.4) * SR)
    e = env(n, attack=0.25, decay=1.2, sustain=0.75, release=0.4)
    for j, f in enumerate(freqs):
        for det, pan in ((0.997, -0.4), (1.003, 0.4)):
            sig = saw(f * det, n, harmonics=8) * e
            add(buf, at, sig, vol, pan)


def bass_note(buf, at, f, dur, vol=0.34):
    n = int(dur * SR)
    e = env(n, attack=0.004, decay=0.18, sustain=0.6, release=0.03)
    sig = (saw(f, n, harmonics=10) * 0.7 + square(f, n, harmonics=5) * 0.3) * e
    add(buf, at, sig, vol)


def lead_note(buf, at, f, dur, vol=0.14):
    n = int(dur * SR)
    e = env(n, attack=0.006, decay=0.22, sustain=0.55, release=0.06)
    sig = square(f, n, harmonics=7) * e
    add(buf, at, sig, vol, pan=-0.2)
    # эхо
    add(buf, at + 0.28, sig, vol * 0.35, pan=0.3)


def make_wav(path, stereo, loop_len):
    # бесшовный луп: хвост накладывается на начало
    tail = stereo[loop_len:]
    out = stereo[:loop_len].copy()
    out[: len(tail)] += tail
    # мягкий клиппинг + нормализация
    out = np.tanh(out * 1.1)
    peak = np.abs(out).max()
    if peak > 0:
        out = out / peak * 0.88
    # фейд-ин 10 мс
    fi = int(0.01 * SR)
    out[:fi] *= np.linspace(0, 1, fi)[:, None]
    pcm = (out * 32767).astype(np.int16)
    with wave.open(path, "w") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())
    print("wav:", path, f"{len(pcm)/SR:.1f}s")


def encode(wav, mp3):
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", "-i", wav,
         "-codec:a", "libmp3lame", "-q:a", "4", mp3],
        check=True,
    )
    print("mp3:", mp3, f"{os.path.getsize(mp3)/1e6:.2f} MB")


def gen_lobby():
    bpm = 100
    bar = 4 * 60 / bpm  # 2.4 s
    loops = 8
    loop_len = int(bar * 4 * loops * SR)
    total = loop_len + int(2.0 * SR)
    buf = np.zeros((total, 2))
    np.random.seed(7)

    # Am F C G — по бару, 8 циклов
    chords = [
        [220.00, 261.63, 329.63],  # Am
        [174.61, 220.00, 261.63],  # F
        [261.63, 329.63, 392.00],  # C
        [196.00, 246.94, 293.66],  # G
    ]
    roots = [55.00, 43.65, 65.41, 49.00]
    # мелодия-арпеджио по циклу (ноты Am пентатонiki)
    arp = [440.0, 523.25, 659.25, 523.25, 440.0, 392.0, 440.0, 329.63]

    for cyc in range(loops):
        for b in range(4):
            at = (cyc * 4 + b) * bar
            ch = chords[b]
            # пэд
            chord_pad(buf, at, ch + [ch[0] * 2], bar, vol=0.13)
            # бас: восьмые, корень/октава
            for e in range(8):
                f = roots[b] * (2 if e % 4 == 3 else 1)
                bass_note(buf, at + e * bar / 8, f, bar / 8 * 0.9)
            # барабаны
            for beat in range(4):
                kick(buf, at + beat * bar / 4, vol=0.8)
                if beat in (1, 3):
                    snare(buf, at + beat * bar / 4, vol=0.28)
                hat(buf, at + beat * bar / 4 + bar / 8, vol=0.10)
                hat(buf, at + beat * bar / 4, vol=0.07)
            hat(buf, at + bar - bar / 8, vol=0.14, open_=True)
            # лид: по одной ноте на бар (через одну)
            if (cyc + b) % 2 == 0:
                lead_note(buf, at + bar / 2, arp[(cyc * 4 + b) % len(arp)], bar / 2)

    make_wav(os.path.join(OUT, "lobby.wav"), buf, loop_len)
    encode(os.path.join(OUT, "lobby.wav"), os.path.join(OUT, "lobby.mp3"))
    os.remove(os.path.join(OUT, "lobby.wav"))


def gen_battle():
    bpm = 128
    bar = 4 * 60 / bpm  # 1.875 s
    loops = 10
    loop_len = int(bar * 4 * loops * SR)
    total = loop_len + int(2.0 * SR)
    buf = np.zeros((total, 2))
    np.random.seed(13)

    chords = [
        [220.00, 261.63, 329.63],  # Am
        [174.61, 220.00, 261.63],  # F
        [261.63, 329.63, 392.00],  # C
        [196.00, 246.94, 293.66],  # G
    ]
    roots = [55.00, 43.65, 65.41, 49.00]
    # шестнадцатые-арпеджио по нотам аккорда
    arp_pat = [0, 1, 2, 1, 0, 2, 1, 2]

    for cyc in range(loops):
        for b in range(4):
            at = (cyc * 4 + b) * bar
            ch = chords[b]
            chord_pad(buf, at, ch, bar, vol=0.09)
            # бас: шестнадцатые driving
            for s in range(16):
                f = roots[b] * (2 if s % 8 >= 6 else 1)
                bass_note(buf, at + s * bar / 16, f, bar / 16 * 0.85, vol=0.30)
            # арпеджио-лид
            for s in range(8):
                f = ch[arp_pat[s]] * 2
                lead_note(buf, at + s * bar / 8, f, bar / 8 * 0.8, vol=0.11)
            # барабаны
            for beat in range(4):
                kick(buf, at + beat * bar / 4, vol=0.95)
                if beat in (1, 3):
                    snare(buf, at + beat * bar / 4, vol=0.4)
                for s in range(4):
                    hat(buf, at + beat * bar / 4 + s * bar / 16,
                        vol=0.09 if s % 2 == 0 else 0.05)
            if b == 3:
                hat(buf, at + bar - bar / 8, vol=0.16, open_=True)

    make_wav(os.path.join(OUT, "battle.wav"), buf, loop_len)
    encode(os.path.join(OUT, "battle.wav"), os.path.join(OUT, "battle.mp3"))
    os.remove(os.path.join(OUT, "battle.wav"))


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    gen_lobby()
    gen_battle()
"""Synthesize the WhispeRRust notification sounds.

Usage: python desktop/scripts/generate_sounds.py

Writes 48 kHz 16-bit stereo WAV files to desktop/src-tauri/sounds/. The output is
deterministic. Every cue starts and ends at digital silence, so playback never
cuts a waveform mid-cycle (the audible click of the former Win32 Beep tones).

All cues share one mallet-like voice and the D major scale. Direction carries
the meaning: up = recording starts, down = recording stops, low = error.
"""

import wave
from pathlib import Path

import numpy as np

RATE = 48_000
OUT_DIR = Path(__file__).resolve().parent.parent / "src-tauri" / "sounds"

LEAD_S = 0.008  # Silence before the attack while the output stream opens.
TAIL_S = 0.060  # Silence after the decay before the output stream closes.
ATTACK_S = 0.005
FADE_S = 0.050

D4, FS4, A4 = 293.66, 369.99, 440.00
D5, FS5, A5 = 587.33, 739.99, 880.00
D6 = 1174.66

# (frequency ratio, amplitude, decay multiplier): higher partials die first.
MALLET = [(1.0, 1.0, 1.0), (2.0, 0.22, 0.55), (3.01, 0.07, 0.32), (4.02, 0.03, 0.2)]
# More low harmonics keep the error audible on small laptop speakers.
MUTED = [(1.0, 1.0, 1.0), (2.0, 0.45, 0.7), (3.0, 0.20, 0.5), (4.0, 0.07, 0.35)]

# name: (partials, target level in dBFS RMS, peak dBFS cap, length s,
#        [(onset s, frequency, decay s, gain)])
CUES = {
    "start": (MALLET, -23.0, -9.0, 0.42, [(0.0, D5, 0.09, 0.8), (0.075, A5, 0.12, 1.0)]),
    "stop": (MALLET, -24.0, -10.0, 0.42, [(0.0, A5, 0.08, 0.9), (0.075, D5, 0.12, 0.9)]),
    "done": (MALLET, -27.0, -13.0, 0.36, [(0.0, D6, 0.10, 1.0), (0.0, A5, 0.08, 0.35)]),
    "ready": (
        MALLET, -23.0, -9.0, 0.75,
        [(0.0, D5, 0.12, 0.75), (0.09, FS5, 0.14, 0.8), (0.18, A5, 0.22, 1.0)],
    ),
    "error": (
        MUTED, -21.0, -8.0, 0.55,
        [(0.0, A4, 0.08, 1.0), (0.0, FS4, 0.08, 0.5), (0.13, D4, 0.14, 1.0)],
    ),
}


def note(freq, decay, partials, count):
    t = np.arange(count) / RATE
    tone = sum(
        amp * np.sin(2 * np.pi * freq * ratio * t) * np.exp(-t / (decay * mult))
        for ratio, amp, mult in partials
    )
    attack = int(ATTACK_S * RATE)
    tone[:attack] *= 0.5 - 0.5 * np.cos(np.pi * np.arange(attack) / attack)
    return tone


def room(count, seed):
    """Short, dark room impulse that gives the dry tones some air."""
    rng = np.random.default_rng(seed)
    t = np.arange(count) / RATE
    noise = rng.standard_normal(count) * np.exp(-t / 0.055)
    kernel = np.hanning(33)
    impulse = np.convolve(noise, kernel / kernel.sum(), mode="same")
    return impulse / np.sqrt(np.sum(impulse**2))


def render(partials, rms_db, peak_db, length, notes):
    count = int(length * RATE)
    dry = np.zeros(count)
    for onset, freq, decay, gain in notes:
        first = int(onset * RATE)
        dry[first:] += gain * note(freq, decay, partials, count - first)

    channels = []
    for seed in (7, 11):  # A different room per side gives a gentle stereo width.
        wet = np.convolve(dry, room(int(0.2 * RATE), seed))[:count]
        channels.append(dry + 0.10 * wet)
    audio = np.stack(channels, axis=1)

    fade = int(FADE_S * RATE)
    audio[-fade:] *= (0.5 + 0.5 * np.cos(np.pi * np.arange(1, fade + 1) / fade))[:, None]

    # Loudness over the loudest 150 ms, so short and long cues feel equal.
    window = np.ones(int(0.15 * RATE)) / int(0.15 * RATE)
    loudest = np.sqrt(np.convolve((audio**2).mean(axis=1), window, mode="valid").max())
    gain = min(10 ** (rms_db / 20) / loudest, 10 ** (peak_db / 20) / np.abs(audio).max())
    audio *= gain

    silence = lambda seconds: np.zeros((int(seconds * RATE), 2))
    return np.concatenate([silence(LEAD_S), audio, silence(TAIL_S)])


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name, spec in CUES.items():
        audio = render(*spec)
        pcm = np.round(audio * 32767).astype("<i2")
        assert not pcm[0].any() and not pcm[-1].any()
        with wave.open(str(OUT_DIR / f"{name}.wav"), "wb") as out:
            out.setnchannels(2)
            out.setsampwidth(2)
            out.setframerate(RATE)
            out.writeframes(pcm.tobytes())
        peak = 20 * np.log10(np.abs(audio).max())
        print(f"{name:6} {len(pcm) / RATE * 1000:4.0f} ms  peak {peak:6.1f} dBFS  {pcm.nbytes // 1024} KiB")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""The film of the README: the clips of tools/readme-media.sh with captions, a title and a quiet tune made here.
Usage: film.py REPO RECORDINGS  → RECORDINGS/yami.mp4 (under 10 MB: the size GitHub takes)."""
import subprocess, sys, wave
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont

root, w = Path(sys.argv[1]), Path(sys.argv[2])
W, H, FPS, FADE = 1600, 900, 30, 0.4
VERSION = ".".join(sys.argv[3].split(".")[:2]) if len(sys.argv) > 3 else "4.0"
BG, TEXT, DIM, EDGE, ACC = (13, 12, 11), (236, 231, 224), (150, 144, 136), (74, 70, 65), (168, 162, 156)
CLIPS = [("desk", "everyday desktop", "dock wave · player in the bar · launcher that counts", 11.0), ("wave", "theme corrosion", "a new colour eats the old one, pixel by pixel", 9.8),
    ("music", "music, drawn anew", "12 visualizers · sharp covers · lyrics in time", 10.6), ("snap", "desk mode", "title bars, snapping, one double click to maximize", 9.8),
    ("settings", "make it yours", "icons, colours, fonts, bar and dock, live", 9.6), ("newyear", "new year update", "snow, lights and fireworks at midnight", 7.2)]
def font(n): return ImageFont.truetype(str(root / "fonts/Tiny5.ttf"), n)
def crisp(d): d.fontmode = "1"; return d

def caption(name, title, sub):
    im = Image.new("RGBA", (W, H)); d = crisp(ImageDraw.Draw(im))
    tw = int(max(d.textlength(title, font(32)), d.textlength(sub, font(16)))) + 44
    x, y = W - tw - 34, H - 122 - 76
    d.rectangle((x + 6, y + 6, x + tw + 5, y + 81), fill=(0, 0, 0, 150))
    for k, c in ((0, EDGE), (2, BG)): d.rectangle((x + 4 + k, y + k, x + tw - 5 - k, y + 75 - k), fill=c + (242,)); d.rectangle((x + k, y + 4 + k, x + tw - 1 - k, y + 71 - k), fill=c + (242,))
    d.rectangle((x + 10, y + 16, x + 13, y + 59), fill=ACC)
    d.text((x + 24, y + 8), title, font=font(32), fill=TEXT); d.text((x + 24, y + 46), sub, font=font(16), fill=DIM)
    im.save(w / f"cap-{name}.png")

def card(name, big, small):
    im = Image.new("RGB", (W, H), BG); d = crisp(ImageDraw.Draw(im))
    for y in range(14, H, 32):
        for x in range(14, W, 32): d.rectangle((x, y, x + 1, y + 1), fill=(34, 32, 30))
    # the logo as it is: .github/assets/logo.svg, drawn by the same squares
    subprocess.run(["rsvg-convert", "-h", "250", str(root / ".github/assets/logo.svg"), "-o", str(w / "logo.png")], check=True)
    logo = Image.open(w / "logo.png").convert("RGBA"); im.paste(logo, ((W - logo.width) // 2, 180), logo)
    for t, s, y, c in ((big, 96, 470, TEXT), (small, 32, 600, DIM)): d.text(((W - d.textlength(t, font(s))) // 2, y), t, font=font(s), fill=c)
    im.save(w / f"{name}.png")

def tune(seconds):
    rate = 48000; t = np.arange(int(seconds * rate)) / rate; out = np.zeros((2, t.size)); rng = np.random.default_rng(7)
    hz = lambda m: 440 * 2 ** ((m - 69) / 12); beat = 60 / 76
    def add(at, y, pan=0.0):
        i = int(at * rate); n = min(y.size, t.size - i)
        if n > 0: out[0, i:i + n] += y[:n] * (1 - pan) * 0.7; out[1, i:i + n] += y[:n] * (1 + pan) * 0.7
    chords = [(45, 60, 64, 67, 71), (41, 57, 60, 64, 67), (48, 55, 60, 64, 71), (43, 59, 62, 66, 69)]
    bar = 4 * beat; k = 0
    while k * bar < seconds:
        c = chords[k % 4]; n = int((bar + 1.4) * rate); x = np.arange(n) / rate; env = np.minimum(x / 0.9, 1) * np.minimum((x[-1] - x) / 1.4, 1)
        for j, m in enumerate(c[1:]):
            for det in (-0.06, 0.07): add(k * bar, env * 0.045 * (np.sin(2 * np.pi * hz(m + det) * x) + 0.25 * np.sin(4 * np.pi * hz(m + det) * x)), (-0.6, 0.5, -0.3, 0.6)[j] )
        x = np.arange(int(bar * rate)) / rate; add(k * bar, 0.17 * np.sin(2 * np.pi * hz(c[0]) * x) * np.exp(-x * 0.7) * np.minimum(x / 0.02, 1))
        if k >= 1:
            for s in range(8):
                if rng.random() < 0.68:
                    x = np.arange(int(1.6 * rate)) / rate; f = hz(c[1 + int(rng.integers(4))] + 12); y = 0.085 * np.sin(2 * np.pi * f * x + 1.4 * np.exp(-x * 9) * np.sin(4 * np.pi * f * x)) * np.exp(-x * 3.6) * np.minimum(x / 0.004, 1)
                    for e in range(3): add(k * bar + s * beat / 2 + e * beat * 0.75, y * 0.42 ** e, (0.45, -0.5, 0.3)[e] * (1 if s % 2 else -1))
        if k >= 2:
            for b in (0, 2, 2.75): x = np.arange(int(0.35 * rate)) / rate; add((k * 4 + b) * beat, 0.3 * np.sin(2 * np.pi * (46 * x + 4 * (1 - np.exp(-x * 26)))) * np.exp(-x * 11))
            for b in (1, 3): x = np.arange(int(0.16 * rate)) / rate; add((k * 4 + b) * beat, 0.05 * np.diff(rng.standard_normal(x.size + 1)) * np.exp(-x * 30))
        k += 1
    for at in rng.uniform(0, seconds, int(seconds * 7)): add(at, 0.02 * rng.standard_normal(60) * np.hanning(60), rng.uniform(-0.8, 0.8))
    out *= np.minimum(np.minimum(t / 1.0, 1), np.clip((seconds - t) / 3.0, 0, 1)); out = np.tanh(out / np.abs(out).max() * 1.1) * 0.75
    with wave.open(str(w / "tune.wav"), "wb") as f: f.setnchannels(2); f.setsampwidth(2); f.setframerate(rate); f.writeframes((out.T * 32767).astype("<i2").tobytes())

card("intro", f"yami {VERSION}", "a pixel-art desktop shell for Wayland"); card("outro", "yami", "github.com/Trendorin/yami")
for c in CLIPS: caption(*c[:3])
parts = [("intro", 2.4)] + [(c[0], c[3]) for c in CLIPS] + [("outro", 3.0)]
args, graph = [], []
for i, (n, sec) in enumerate(parts):
    if n in ("intro", "outro"): args += ["-loop", "1", "-framerate", str(FPS), "-t", str(sec), "-i", str(w / f"{n}.png")]; graph.append(f"[{i}:v]format=yuv420p,setsar=1[p{i}]")
    else: args += ["-t", str(sec), "-i", str(w / n / "v.mkv")]
for i, (n, sec) in enumerate(parts):
    if n in ("intro", "outro"): continue
    k = len(parts) + i - 1; args += ["-loop", "1", "-framerate", str(FPS), "-t", str(sec), "-i", str(w / f"cap-{n}.png")]
    graph.append(f"[{i}:v]fps={FPS},scale={W}:{H}:flags=lanczos[s{i}];[{k}:v]format=rgba,fade=in:st=0.5:d=0.3:alpha=1,fade=out:st=3.6:d=0.4:alpha=1[c{i}];[s{i}][c{i}]overlay,tpad=stop_mode=clone:stop_duration=1,trim=duration={sec},setpts=PTS-STARTPTS,format=yuv420p,setsar=1[p{i}]")
at, last = 0.0, "p0"
for i in range(1, len(parts)):
    at += parts[i - 1][1] - FADE; graph.append(f"[{last}][p{i}]xfade=transition=pixelize:duration={FADE}:offset={at:.3f}[x{i}]"); last = f"x{i}"
total = at + parts[-1][1]; tune(total); args += ["-i", str(w / "tune.wav")]
rate = int(9.4 * 8 * 1024 * 1024 / total / 1000 - 128)
cmd = ["ffmpeg", "-v", "error", "-y", *args, "-filter_complex", ";".join(graph), "-map", f"[{last}]", "-c:v", "libx264", "-preset", "medium", "-b:v", f"{rate}k", "-maxrate", f"{rate * 3}k", "-bufsize", f"{rate * 6}k", "-pix_fmt", "yuv420p", "-r", str(FPS)]
log = str(w / "x264")
subprocess.run(cmd + ["-pass", "1", "-passlogfile", log, "-an", "-f", "null", "-"], check=True)
subprocess.run(cmd + ["-pass", "2", "-passlogfile", log, "-map", f"{len(parts) + len(CLIPS)}:a", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart", str(w / "yami.mp4")], check=True)
print(f"film: {total:.0f} s, {(w / 'yami.mp4').stat().st_size / 1048576:.1f} MB")

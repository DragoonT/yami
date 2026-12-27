# The set of the README pictures (tools/readme-media.sh): `tools/nest.sh --prep` sources it before the shell starts.
# Nothing of this machine gets into a frame: made-up apps, sound devices, songs and files; no system bus, so no
# network names, Bluetooth devices or battery.
D="$HOME/.demo"
mkdir -p "$D/apps" "$D/music" "$HOME"/{Documents,Downloads,Music,Pictures,Projects,Videos}
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$NEST_DIR/run/no-system-bus" USER=yami LOGNAME=yami HOSTNAME=yami
export XDG_DATA_DIRS="$D/share"
mkdir -p "$D/share/applications"
for x in icons pixmaps mime fonts glib-2.0 X11 locale terminfo wayland-sessions; do [[ -e /usr/share/$x ]] && ln -s "/usr/share/$x" "$D/share/$x"; done
[[ -d ${DEMO_ICONS:-} ]] && mkdir -p "$HOME/.local/share/icons" && ln -s "$DEMO_ICONS" "$HOME/.local/share/icons/"
MODS="${YAMI_MODULES_DIR:-$ROOT/../yami-modules}"
for x in files view play shot greet; do
  [[ -x $MODS/yami-$x/target/release/yami-$x ]] && ln -sf "$(realpath "$MODS/yami-$x/target/release/yami-$x")" "$NEST_DIR/bin/yami-$x"
done
entry() { # id icon exec name comment
  printf '[Desktop Entry]\nType=Application\nName=%s\nComment=%s\nIcon=%s\nExec=%s\nStartupWMClass=%s\nCategories=Utility;\n' "$4" "$5" "$2" "$3" "$1" >"$D/share/applications/$1.desktop"
}
entry yami-files system-file-manager yami-files Files "File manager"
entry kitty kitty "kitty" Terminal "Fast terminal"
entry firefox firefox true Firefox "Web browser"
entry org.telegram.desktop org.telegram.desktop true Telegram "Messenger"
entry steam steam true Steam "Games"
entry discord discord true Discord "Voice and chat"
entry com.obsproject.Studio com.obsproject.Studio true "OBS Studio" "Recording and streaming"
entry yami-view eog yami-view Images "Image viewer"
entry yami-play mpv yami-play Player "Video and music"
entry btop btop true btop++ "System monitor"
entry zed zed true Zed "Code editor"
entry gimp gimp true GIMP "Image editor"
entry blender blender true Blender "3D"

# ── sound: two devices under plain names, and a song nobody has heard ──
cat >"$NEST_DIR/bin/pactl" <<'P'
#!/usr/bin/python3 -I
import json, os, sys, time
a = [x for x in sys.argv[1:] if x not in ("-f", "json")]
f = os.path.join(os.environ["HOME"], ".demo/volume")
vol = int(open(f).read()) if os.path.exists(f) else 64
def dev(i, n, d, v): return {"index": i, "name": n, "description": d, "mute": False, "ports": [], "active_port": "", "volume": {"mono": {"value": v * 65536 // 100}}, "properties": {}}
if a[:1] == ["subscribe"]:
    was = vol
    while True:
        time.sleep(0.05)
        now = int(open(f).read() or was) if os.path.exists(f) else was
        if now != was: print("Event 'change' on sink #1", flush=True); was = now
elif a[:1] == ["info"]: print(json.dumps({"default_sink_name": "phones", "default_source_name": "mic"}))
elif a[:2] == ["list", "sinks"]: print(json.dumps([dev(1, "phones", "Headphones", vol), dev(2, "speakers", "Speakers", 40)]))
elif a[:2] == ["list", "sources"]: print(json.dumps([dev(3, "mic", "USB microphone", 80)]))
elif a[:1] == ["set-sink-volume"]:
    v = a[-1].rstrip("%"); vol = vol + int(v) if v[0] in "+-" else int(float(v)); open(f, "w").write(str(max(0, min(100, vol))))
elif a[:1] == ["list"]: print("[]")
P
cat >"$NEST_DIR/bin/parec" <<'P'
#!/usr/bin/python3 -I
# a beat of 120 a minute: kick, bass, a pad of three voices and hats, at the pace of a real capture
import sys, time
import numpy as np
arg = lambda k, d: next((int(a.split("=")[1]) for a in sys.argv if a.startswith(k)), d)
rate, ch = arg("--rate=", 48000), arg("--channels=", 1)
n, i, start = rate // 100, 0, time.monotonic()
rng = np.random.default_rng(4)
while True:
    t = np.arange(i, i + n) / rate
    b = t * 2 % 1; bar = int(t[0] / 2) % 4; step = int(t[0] * 4)
    root = [55, 65.4, 49, 73.4][bar]
    x = np.sin(2 * np.pi * (48 * b + 7 * (1 - np.exp(-b * 18)))) * np.exp(-b * 7) * 0.9
    x += 0.35 * np.sign(np.sin(2 * np.pi * root * 2 * t)) * np.exp(-(t * 4 % 1) * 3)
    for k, m in enumerate((4, 5, 6, 8, 12)):
        x += 0.16 * np.sin(2 * np.pi * root * m * t + 2 * np.sin(t * (1 + k))) * (0.6 + 0.4 * np.sin(t * (0.7 + k * 0.4)))
    lead = root * [8, 10, 12, 16, 12, 20, 16, 24][step % 8]
    x += 0.3 * np.sin(2 * np.pi * lead * t) * np.exp(-(t * 4 % 1) * 4)
    x += 0.22 * rng.standard_normal(n) * np.exp(-(t * 4 % 1) * 14)
    s = (np.clip(x * 0.5, -1, 1) * 24000).astype("<i2")
    sys.stdout.buffer.write(np.repeat(s, ch).tobytes()); sys.stdout.flush()
    i += n; time.sleep(max(0, start + i / rate - time.monotonic()))
P
for x in nmcli bluetoothctl ddcutil brightnessctl; do printf '#!/bin/sh\nexit 1\n' >"$NEST_DIR/bin/$x"; done
chmod +x "$NEST_DIR"/bin/{pactl,parec,nmcli,bluetoothctl,ddcutil,brightnessctl}

# ── three songs: covers drawn here in ash greys, the shell takes its music colours from them; words written here ──
cat >"$D/player.py" <<'PY'
import math, os, random, sys, time, dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
from PIL import Image, ImageDraw
d = sys.argv[1]
def mix(a, b, k): return tuple(int(x + (y - x) * k) for x, y in zip(a, b))
def cover(n):
    random.seed(n); im = Image.new("RGB", (96, 96)); p = im.load(); g = ImageDraw.Draw(im)
    top, low, sun, dark = [((20, 19, 18), (128, 123, 117), (236, 231, 224), (10, 10, 9)), ((14, 14, 14), (98, 95, 91), (246, 243, 238), (8, 8, 8)), ((30, 29, 27), (158, 152, 144), (226, 220, 211), (14, 13, 12))][n]
    for y in range(96):
        for x in range(96):
            k = min(1, y / 62) + ([0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5][(y % 4) * 4 + x % 4] / 16 - 0.5) * 0.14
            p[x, y] = mix(top, low, max(0, min(1, round(k * 9) / 9)))
    for _ in range(46): p[random.randrange(96), random.randrange(34)] = (255, 244, 230)
    cx, cy, r = [(48, 46, 21), (66, 26, 11), (30, 42, 17)][n]; g.ellipse((cx - r, cy - r, cx + r, cy + r), fill=sun)
    if n == 0:
        for k, y in enumerate(range(50, 68, 4)): g.rectangle((cx - r, y, cx + r, y + k // 2), fill=mix(low, dark, 0.2))
    if n == 1:
        x = 0
        while x < 96:
            w, h = random.randrange(8, 15), random.randrange(22, 58); g.rectangle((x, 96 - h, x + w - 2, 96), fill=dark)
            for a in range(x + 2, x + w - 3, 3):
                for b in range(98 - h, 94, 4):
                    if random.random() < 0.45: g.rectangle((a, b, a + 1, b + 1), fill=random.choice([sun, low, (200, 194, 186)]))
            x += w
    else:
        for layer in range(3):
            c = mix(low, dark, 0.45 + layer * 0.27)
            for x in range(96):
                h = 18 - layer * 5 + 7 * math.sin(x / (9 - layer) + n * 2 + layer * 2) + 4 * math.sin(x / 3.7 + layer)
                g.line((x, 96 - 14 - h * (1.2 - layer * 0.2) - (2 - layer) * 5, x, 96), fill=c)
    f = f"{d}/song{n}"; os.makedirs(f, exist_ok=True)
    im.resize((768, 768), Image.NEAREST).save(f + "/cover.png", compress_level=1); return f
SONGS = [("Pixel Rain", "Ash Field", "Night Bus", ["the rain comes down in little squares", "and every drop knows where it lands", "the city hums a quiet tune", "we hold the light in both our hands", "whole pixels falling, one by one", "nothing blurred and nothing gone"]),
    ("Last Train Home", "Neon Harbour", "Windows", ["the last train leaves at half past two", "a thousand windows, one is you", "the lights go by like falling stars", "we never asked them who we are", "keep the window open wide", "the night is warmer from inside"]),
    ("Ember", "Paper Mountains", "Low Sun", ["low sun over paper hills", "the wind sat down, the road is still", "keep an ember for the cold", "keep a story, half untold", "morning finds us on the way", "with nothing left we need to say"])]
meta = []
for n, (t, a, al, words) in enumerate(SONGS):
    f = cover(n); open(f + "/song.mp3", "w").close()
    lines = [(0, "♪")] + [(2 + i * 3.4, words[i % len(words)]) for i in range(60)]
    open(f + "/song.lrc", "w").write("".join(f"[{int(s // 60):02}:{s % 60:05.2f}]{w}\n" for s, w in lines))
    meta.append(dbus.Dictionary({"mpris:trackid": dbus.ObjectPath(f"/t/{n}"), "mpris:length": dbus.Int64((203 + n * 17) * 1000000), "xesam:title": t, "xesam:album": al, "xesam:artist": dbus.Array([a], signature="s"),
        "xesam:url": f"file://{f}/song.mp3", "mpris:artUrl": f"file://{f}/cover.png"}, signature="sv"))
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True); bus = dbus.SessionBus(); P = "org.mpris.MediaPlayer2.Player"
st = {"n": 0, "at": 38.0, "t": time.monotonic(), "on": True}
def pos(): return st["at"] + (time.monotonic() - st["t"] if st["on"] else 0)
def props(): return {"PlaybackStatus": "Playing" if st["on"] else "Paused", "Position": dbus.Int64(int(pos() * 1e6)), "Rate": 1.0, "Volume": 1.0, "CanControl": True, "CanPlay": True, "CanPause": True, "CanGoNext": True, "CanGoPrevious": True, "CanSeek": True, "Metadata": meta[st["n"]]}
class Player(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, i, k): return props()[k] if i == P else "Music"
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, i): return props() if i == P else {"Identity": "Music"}
    @dbus.service.signal("org.freedesktop.DBus.Properties", signature="sa{sv}as")
    def PropertiesChanged(self, i, c, x): pass
    @dbus.service.signal(P, signature="x")
    def Seeked(self, x): pass
    def tell(self): p = props(); self.PropertiesChanged(P, {k: p[k] for k in ("PlaybackStatus", "Metadata")}, []); self.Seeked(p["Position"])
    @dbus.service.method(P)
    def PlayPause(self): st.update(at=pos(), t=time.monotonic(), on=not st["on"]); self.tell()
    def go(self, k): st.update(n=(st["n"] + k) % len(SONGS), at=8.0 if k else 38.0, t=time.monotonic(), on=True); self.tell()
    @dbus.service.method(P)
    def Next(self): self.go(1)
    @dbus.service.method(P)
    def Previous(self): self.go(-1)
name = dbus.service.BusName("org.mpris.MediaPlayer2.music", bus); Player(bus, "/org/mpris/MediaPlayer2"); GLib.MainLoop().run()
PY
play_music() { python3 -I "$D/player.py" "$D/music" >"$OUT/player.log" 2>&1 & pids+=($!); }

# ── files: the project's own palette pictures ──
mkdir -p "$HOME"/Pictures/{Projects,Music}
"$DEV" shots demo "$HOME/Pictures" && rm -rf "$HOME"/Pictures/{Projects,Music,notes.md,todo.txt}
printf '# yami\n\nA pixel-art desktop for Wayland.\n' >"$HOME/Documents/notes.md"
printf 'ship 4.0\n' >"$HOME/Documents/todo.txt"
printf 'PS1="\\[\\e[1m\\]yami\\[\\e[0m\\] > "\nPROMPT_COMMAND=\n' >"$HOME/.bashrc"

printf '{"devices":false,"zoom":3}\n' >"$HOME/.config/yami/files.json"
export SHELL=/bin/bash
mkdir -p "$HOME/.config/kitty"
cat >"$HOME/.config/kitty/kitty.conf" <<'K'
font_family Terminess Nerd Font
font_size 13
background #100f0e
foreground #d8d3cc
cursor #a8a29c
window_padding_width 12
confirm_os_window_close 0
update_check_interval 0
K

# a pointer that moves like a hand: eased, ~60 steps a second
AT=(960 540)
glide() { # X Y [seconds]
  local x y
  while read -r x y; do say move "$x" "$y"; sleep 0.012; done < <(awk -v a="${AT[0]}" -v b="${AT[1]}" -v c="$1" -v d="$2" -v t="${3:-0.5}" 'BEGIN { n = int(t * 60); if (n < 1) n = 1; for (i = 1; i <= n; i++) { k = i / n; k = k * k * (3 - 2 * k); printf "%d %d\n", a + (c - a) * k, b + (d - b) * k } }')
  AT=("$1" "$2")
}
tap() { down "${1:-left}"; sleep 0.04; up "${1:-left}"; }
type_out() { local i; for ((i = 0; i < ${#1}; i++)); do say text "${1:i:1}"; sleep "${2:-0.07}"; done; }
mkdir -p "$YAMI_GREET_LOOK"  # the shell shares its look with the login screen only when there is a place for it

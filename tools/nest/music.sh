# The music module of the bar in a live compositor (sourced by tools/nest.sh) with a made-up player on the private
# bus: the popup jumps out under the pointer, stays while the pointer is on it, leaves with it; a click opens the window.
# set: {"barCenter":["media"],"lyricsNet":false,"mediaArtNet":false,"music":{"hoverMs":120}}
# the sound: a kick twice a second under a wandering tone, at the pace of a real capture
cat >"$NEST_DIR/bin/parec" <<'P'
#!/usr/bin/python3 -I
import math, struct, sys, time
rate = next((int(a.split("=")[1]) for a in sys.argv if a.startswith("--rate=")), 48000)
ch = next((int(a.split("=")[1]) for a in sys.argv if a.startswith("--channels=")), 1)
n, i, start = rate // 100, 0, time.monotonic()
def at(i):
    t = i / rate; k = t * 2 % 1
    return int(9000 * (math.sin(400 * t) * (1 - k) ** 6 * 2 + math.sin(2 * math.pi * (600 + 400 * math.sin(t)) * t) * 0.5))
while True:
    sys.stdout.buffer.write(b"".join(struct.pack("<h", at(j)) * ch for j in range(i, i + n))); sys.stdout.flush()
    i += n; time.sleep(max(0, start + i / rate - time.monotonic()))
P
chmod +x "$NEST_DIR/bin/parec"
python3 -I - "$HOME" >"$OUT/player.log" 2>&1 <<'PY' &
import os, sys, dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
from PIL import Image
home = sys.argv[1]
def song(n):
    d = f"{home}/album{n}"; os.makedirs(d, exist_ok=True)
    # a different large cover every time: whatever keeps them shows in the memory
    grey = Image.linear_gradient("L").resize((1500, 1500)); turn = grey.rotate(90)
    Image.merge("RGB", (grey, turn, grey.point(lambda v: (v + n * 37) % 256))).save(d + "/cover.png", compress_level=1)
    open(d + "/song.lrc", "w").write("[00:00.00]one line of the song\n[03:00.00]the last line\n")
    open(d + "/song.mp3", "w").close()
    return dbus.Dictionary({"mpris:trackid": dbus.ObjectPath(f"/t/{n}"), "mpris:length": dbus.Int64(200000000), "xesam:title": f"Pixel Rain {n}", "xesam:album": "Night Bus",
        "xesam:artist": dbus.Array(["Ash Field"], signature="s"), "xesam:url": f"file://{d}/song.mp3"}, signature="sv")
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
P = "org.mpris.MediaPlayer2.Player"
props = {"PlaybackStatus": "Playing", "Position": dbus.Int64(5000000), "Rate": 1.0, "Volume": 1.0, "CanControl": True, "CanPlay": True, "CanPause": True, "CanGoNext": True, "CanGoPrevious": True, "CanSeek": True,
    "Metadata": song(0)}
track = 0
class Player(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, i, k): return props[k] if i == P else "nest"
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, i): return props if i == P else {"Identity": "nest"}
    @dbus.service.signal("org.freedesktop.DBus.Properties", signature="sa{sv}as")
    def PropertiesChanged(self, i, c, x): pass
    @dbus.service.method(P)
    def PlayPause(self):
        props["PlaybackStatus"] = "Paused" if props["PlaybackStatus"] == "Playing" else "Playing"
        print(props["PlaybackStatus"], flush=True)
        self.PropertiesChanged(P, {"PlaybackStatus": props["PlaybackStatus"]}, [])
    @dbus.service.method(P)
    def Next(self):
        global track
        track += 1
        props["Metadata"] = song(track)
        self.PropertiesChanged(P, {"Metadata": props["Metadata"]}, [])
name = dbus.service.BusName("org.mpris.MediaPlayer2.nest", bus)
Player(bus, "/org/mpris/MediaPlayer2")
GLib.MainLoop().run()
PY
pids+=($!)
sleep 2
# «None» is the popup under the pointer (it never takes the keyboard), «OnDemand» the window a click opens
popup() { wm --json layers | python3 -c "import json,sys; print(*[l['keyboard_interactivity'] for l in json.load(sys.stdin) if l['namespace'] == 'yami-popup'])"; }
is() { [[ $1 == "$2" ]] || { echo "  got «$1», want «$2»"; return 1; }; }
x=420
shot music-bar
move $x 400; move $x 16; sleep 0.7; shot music-peek
check "the pointer on the module brings the popup out" is "$(popup)" None
move $x 34; move $x 60; move $x 90; sleep 0.6
check "it stays while the pointer is on it" is "$(popup)" None
click 357 122; sleep 0.5; shot music-pause
check "its button pauses the player" is "$(cat "$OUT/player.log")" Paused
click 357 122; sleep 0.3
move 100 600; sleep 0.8; shot music-left
check "and it goes away with the pointer" is "$(popup)" ""
move $x 16; sleep 0.03; move 100 600; sleep 0.5
check "a pointer passing by does not call it" is "$(popup)" ""
click $x 16; sleep 0.8; shot music-window
check "a click opens the music window" is "$(popup)" OnDemand
move 100 600; sleep 0.8
check "which does not leave with the pointer" is "$(popup)" OnDemand
click $x 16; sleep 0.8; shot music-shut
check "a second click closes it and the popup does not jump out in its place" is "$(popup)" ""
move 100 600; sleep 0.2; move $x 16; sleep 0.7
check "back on the module it comes again" is "$(popup)" None
click $x 90; sleep 0.8
check "a click on the popup turns it into the window" is "$(popup)" OnDemand

# ── the window plays along: what it costs, and what a dozen covers leave behind ──
anon() { awk '/^Private_Dirty|^Swap:/ {s += $2} END {print s}' "/proc/$SHELL_PID/smaps_rollup"; }
ticks() { awk '{print $14 + $15}' "/proc/$SHELL_PID/stat"; }
load() { local a b; a="$(ticks)"; sleep 4; b="$(ticks)"; echo $(((b - a) / 4)); }
skip() { local i; for ((i = 0; i < $1; i++)); do playerctl next; sleep 0.45; done; sleep 1; }
move 100 600; sleep 0.5; echo "  the music window open: $(load)% of one core"; shot music-live
skip 5; m0="$(anon)"; skip 12; m1="$(anon)"
echo "  private $m0 → $m1 kB after 12 covers"
check "covers do not pile up" test $((m1 - m0)) -lt 3000
click 100 600; sleep 0.6; echo "  only the bar: $(load)% of one core"
playerctl play-pause; sleep 1.5; quiet="$(load)"; echo "  paused: $quiet% of one core"
check "a pause costs nothing" test "$quiet" -le 2

# Several screens with different scales. Run with --outputs 3840x2160@2,1920x1080@1,2560x1440@1.25
# (sourced by tools/nest.sh): every screen has its bar and wallpaper, windows open where the focus is, a
# screen is unplugged with a window on it, comes back, changes its scale, turns, and the lock covers them all.
# set: {"lang":"en","dock":true,"animations":false,"widgets":[]}
one() { WAYLAND_DISPLAY="$HOST_WL" grim -o "HEADLESS-$1" "$OUT/$2.png"; }
on() { wm focus output "HEADLESS-$1" >/dev/null; sleep 0.25; }
# bar N SCALE: the power button of the bar is red at the right end of the top edge, the wallpaper is not black
bar() {
  one "$1" "bar-$1"
  python3 -I - "$OUT/bar-$1.png" "$2" <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB"); k = float(sys.argv[2]); w, h = im.size
top = im.crop((int(w - 40 * k), 0, w, int(28 * k)))
red = sum(1 for r, g, b in top.get_flattened_data() if r > 120 and g < 90 and b < 90)
low = im.crop((0, h - int(10 * k), w, h))
paper = max(max(p) for p in low.get_flattened_data())
if red < 20 * k * k or paper < 8: sys.exit(f"  {im.size}: red {red}, wallpaper {paper}")
P
}
alive() { kill -0 "$SHELL_PID" && ipc ping >/dev/null; }
busy() { python3 -I -c 'import sys; from PIL import Image; n = len(Image.open(sys.argv[1]).convert("RGB").getcolors(1 << 24)); sys.exit(n < 20)' "$OUT/$1.png"; }
differ() { ! cmp -s "$OUT/$1.png" "$OUT/$2.png"; }
sleep 1
check "a bar on the 4K screen" bar 1 2
check "a bar on the full HD screen" bar 2 1
check "a bar on the 1440p screen" bar 3 1.25

for n in 1 2 3; do
  on $n; one $n "open-$n-a"; ipc launcher; sleep 0.7; one $n "open-$n-b"
  check "programs open on screen $n" differ "open-$n-a" "open-$n-b"
  ipc launcher; sleep 0.4
done

# ── unplugged with a window on it ──
on 3; ipc settings; sleep 0.7
wm output HEADLESS-3 disable >/dev/null; sleep 1
check "the shell lives when the screen with its window is gone" alive
check "the other screens keep their bars" bar 2 1
on 2; one 2 gone-a; ipc launcher; sleep 0.7; one 2 gone-b
check "windows still open" differ gone-a gone-b
ipc launcher; sleep 0.3
wm output HEADLESS-3 enable >/dev/null; sleep 1.5
check "it is back with its bar" bar 3 1.25

# ── the scale, the size and the turn change under it ──
wm output HEADLESS-2 scale 1.5 >/dev/null; sleep 1.2
check "scale 1 to 1.5" bar 2 1.5
wm output HEADLESS-1 scale 1 >/dev/null; sleep 1.2
check "4K without a scale" bar 1 1
wm output HEADLESS-1 scale 3 >/dev/null; sleep 1.2
check "4K at 3" bar 1 3
wm output HEADLESS-2 resolution 1366x768 scale 1 >/dev/null; sleep 1.2
check "a small screen" bar 2 1
wm output HEADLESS-3 transform 90 >/dev/null; sleep 1.2
check "a screen on its side" bar 3 1.25
on 3; ipc settings; sleep 0.7; one 3 side-set; ipc settings; sleep 0.3

# ── every screen gone and back: a laptop with its lid closed ──
for n in 1 2 3; do wm output HEADLESS-$n disable >/dev/null; done; sleep 1
check "the shell lives without screens" alive
for n in 1 2 3; do wm output HEADLESS-$n enable >/dev/null; done; sleep 1.5
check "bars are back: 1" bar 1 3
check "bars are back: 2" bar 2 1
check "bars are back: 3" bar 3 1.25

# ── the lock ──
for n in 1 2 3; do one $n "lock-$n-a"; done
ipc lock; sleep 1.5
for n in 1 2 3; do one $n "lock-$n-b"; check "the lock covers screen $n" differ "lock-$n-a" "lock-$n-b"; done
for i in 1 2; do wm output HEADLESS-2 disable >/dev/null; sleep 0.8; wm output HEADLESS-2 enable >/dev/null; sleep 1.2; done
one 2 lock-2-c
# a client that lost the lock leaves the compositor's own plain colour
check "a screen that comes back is locked too" busy lock-2-c
check "the shell is alive" alive

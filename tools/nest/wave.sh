# The theme wave over a live desktop (sourced by tools/nest.sh): the old screen melts from the pointer, the new
# palette is already under it, and nothing of the wave is left afterwards. Off by default: then no layer at all.
# set: {"themeWave": true, "palette": "blood", "deskIcons": false, "dock": true, "barRight": ["clock"], "widgets": [{"id": 1, "kind": "scene", "on": true, "x": 60, "y": 120}]}
layer() { wm --json layers | grep -q '"namespace":"yami-wave"'; }
gone() { ! layer; }
tone() { python3 -I - "$OUT/$1.png" <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB"); w, h = im.size
px = [im.getpixel((x, y)) for x in range(0, w, 5) for y in range(0, h, 5)]
print(sum(p[2] > p[0] + 12 for p in px) * 100 // len(px))
P
}
[[ $COMP == niri ]] || { echo "wave: niri only (it lists the layers)"; return 0; }
# the pointer is over the wallpaper, where the shell does not see it: the wave must start there all the same
sleep 3; move 900 250; shot wave-0
yami-shell config set palette ice >/dev/null
check "the wave covers the screen" wait_for layer 60
for i in 1 2 3 4 5 6 7 8 9; do shot "wave-$i"; done
check "and leaves nothing behind" wait_for gone 120
sleep 0.5; shot wave-end
check "the new palette is on the screen" test "$(tone wave-end)" -gt "$(tone wave-0)"
check "the shell answers" ipc ping
yami-shell config set themeWave false >/dev/null; sleep 1.2
yami-shell config set palette venom >/dev/null
check "switched off: no layer" test "$(for _ in $(seq 25); do layer && echo x; sleep 0.05; done)" = ""

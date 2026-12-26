# The layout panel as it is really drawn (sourced by tools/nest.sh): the key keeps equal margins above and below.
# The offscreen render has no room for the pop-up motion, so only a live surface shows a panel that lost its height.
wm action switch-layout next; sleep 0.7; shot osd-layout
ipc touchpad on; sleep 0.5; shot osd-touchpad
wm action switch-layout next; sleep 0.7; shot osd
margins() { python3 -I - "$OUT/osd.png" <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB"); w, h = im.size
key = lambda p: p[0] > 150 and p[1] < 60 and p[2] < 70
x = w // 2 - 154 + 14
rows = [y for y in range(h // 2, h - 72) if key(im.getpixel((x, y)))]
if not rows: sys.exit("no key on the screen")
top, bottom = rows[0], rows[-1]
# past the dots of the wallpaper that show through the glass
edge = lambda y, d: next(n for n in range(1, 40) if sum(map(abs, (a - b for a, b in zip(im.getpixel((x, y + d * n)), im.getpixel((x, y + d * (n + 1))))))) > 30)
a, b = edge(top - 2, -1), edge(bottom + 2, 1)
print(f"  above {a}, below {b}")
sys.exit(a != b)
P
}
check "the key of the layout panel is centred" margins

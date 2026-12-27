# The settings window in a live compositor (sourced by tools/nest.sh --size 1600x900): the scroll thumb is
# dragged, the window is resized by its corner and edges, the size is remembered and comes back.
# set: {"lang":"en","dock":false,"animations":false}
glide() { local i n=8; for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); done; sleep 0.15; }
pull() { move "$1" "$2"; sleep 0.1; down; sleep 0.1; glide "$@"; up; sleep 0.5; }
size() { python3 -c "import json; d = json.load(open('$HOME/.config/yami/shell.json')); print(d.get('settingsW', 0), d.get('settingsH', 0))"; }
layer() { if [[ $COMP == niri ]]; then wm --json layers; else wm -t get_outputs -r; fi | grep -c '"yami-settings"'; }
same() { [[ $1 == "$2" ]] || { echo "  got $1, want $2"; return 1; }; }
crop() { WAYLAND_DISPLAY="$HOST_WL" grim -g "560,220 640x520" "$OUT/$1.page.png"; }
side() { WAYLAND_DISPLAY="$HOST_WL" grim -g "376,220 164x480" "$OUT/$1.page.png"; }
other_page() { ! same_page "$@"; }
same_page() { cmp -s "$OUT/$1.page.png" "$OUT/$2.page.png"; }

ipc settings color-apps; sleep 1; move 800 160; sleep 0.2; shot set-top; crop set-top
# ── the scroll thumbs ──
pull 1216 300 1216 900; move 800 160; sleep 0.2; shot set-end; crop set-end
check "the thumb scrolls the page" other_page set-top set-end
pull 1216 700 1216 100; move 800 160; sleep 0.2; shot set-back; crop set-back
check "and back to the very top" same_page set-top set-back
side set-list; pull 543 300 543 800; move 800 160; sleep 0.2; side set-side
check "the list of tabs has one too" other_page set-list set-side

# ── the size ──
pull 1220 756 1340 826; shot set-big
check "the corner changes both sides" same "$(size)" "980 690"
pull 1343 400 1423 460; check "the right edge only the width" same "$(size)" "1060 690"
pull 700 829 760 769; check "the bottom edge only the height" same "$(size)" "1060 630"
pull 1420 766 900 200; shot set-small
check "no narrower than usual, no lower than the least" same "$(size)" "0 400"
pull 1220 536 1900 1200; shot set-most
check "never past the screen" same "$(size)" "$((1600 - 370)) $((900 - 134 - 12))"
ipc settings; sleep 0.5; check "closed" same "$(layer)" 0
ipc settings home; sleep 0.8; shot set-again
check "the size is the same next time" same "$(size)" "1230 754"

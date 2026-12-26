# Windows carried between desks in a live niri (sourced by tools/nest.sh): switching the desk with a window in
# hand, the overview with Mod held, a drop on a desk in the bar, title bars while niri itself leads a window.
wid() { wm --json focused-window | grep -o '"id":[0-9]*' | head -1 | cut -d: -f2; }
desk_of() { wm --json windows | python3 -c "import json,sys; print(next(w['workspace_id'] for w in json.load(sys.stdin) if w['id'] == $1))"; }
place_of() { wm --json windows | python3 -c "import json,sys; print(*[int(v) for v in next(w['layout']['tile_pos_in_workspace_view'] for w in json.load(sys.stdin) if w['id'] == $1)])"; }
here() { wm --json workspaces | python3 -c "import json,sys; print(next(w['id'] for w in json.load(sys.stdin) if w['is_focused']))"; }
glide() { local i n=8; for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); done; sleep 0.15; }
same() { [[ $1 == "$2" ]] || { echo "  got $1, want $2"; return 1; }; }

ipc stacking; sleep 0.3
app; sleep 1.3; wm action set-window-width 700; wm action set-window-height 420; sleep 0.3
app; sleep 1.3; wm action set-window-width 500; wm action set-window-height 300; sleep 0.4
w=$(wid) first=$(here)
read -r x0 y0 <<<"$(place_of "$w")"

# ── the desk changes while the window is in hand ──
# the shell takes the window where the pointer first moves
move 600 200; keydown alt; down; sleep 0.25; move 601 201; sleep 0.1; glide 601 201 500 300
wm action focus-workspace-down; sleep 0.4; second=$(here)
glide 500 300 560 340; shot carry-desk; up; keyup alt; sleep 0.4
check "the window comes along to the new desk" same "$(desk_of "$w")" "$second"
check "and is still under the hand" same "$(place_of "$w")" "$((x0 - 41)) $((y0 + 139))"
move 560 340; keydown alt; down; sleep 0.25; glide 560 340 600 380
wm action focus-workspace-up; sleep 0.4; glide 600 380 620 400; up; keyup alt; sleep 0.4
check "and back to the first one" same "$(desk_of "$w")" "$first"

# ── the overview ──
wm action open-overview; sleep 0.8
check "Mod + left button is niri's in the overview" test -z "$(grep 'Mod+MouseLeft' "$HOME/.config/yami/niri/binds.kdl")"
move 600 300; keydown alt; down; sleep 0.2; glide 600 300 600 600; shot carry-overview; up; keyup alt; sleep 0.4
moved=$(wm --json windows | python3 -c "import json,sys; print(sum(w['workspace_id'] != $first for w in json.load(sys.stdin)))")
check "with Mod held the overview moves a window to another desk" same "$moved" 1
wm action close-overview; sleep 0.6
check "outside the overview the button is the shell's again" grep -q 'Mod+MouseLeft' "$HOME/.config/yami/niri/binds.kdl"

# ── a drop on a desk in the bar ──
wm action focus-workspace 1; sleep 0.4; click 640 600; sleep 0.2
id=$(wm --json windows | python3 -c "import json,sys; print(next(w['id'] for w in json.load(sys.stdin) if w['workspace_id'] == $first))")
wm action focus-window --id "$id"; sleep 0.4
read -r x y <<<"$(place_of "$id")"; shot carry-bar-before
cube=${CUBE_X:-92}
move $((x + 60)) $((y + 60)); keydown alt; down; sleep 0.25; glide $((x + 60)) $((y + 60)) "$cube" 15; shot carry-bar; up; keyup alt; sleep 0.5
check "dropped on a desk in the bar it goes there" test "$(desk_of "$id")" != "$first"
check "to the place it was taken from" same "$(place_of "$id")" "$x $y"

# ── niri leads the window itself (a program's own header does this): other title bars go under the windows ──
layer_of() { wm --json layers | python3 -c "import json,sys; print(*sorted({l['layer'] for l in json.load(sys.stdin) if l['namespace'] == 'yami-title'}))"; }
wm action focus-workspace 1; sleep 0.3
for i in $(wm --json windows | grep -o '"id":[0-9]*,"title"' | grep -o '[0-9]*'); do wm action move-window-to-workspace --window-id "$i" 1; done
wm action focus-workspace 1; sleep 0.3; wm action focus-window --id "$w"; sleep 0.4
sed -i '/Mod+MouseLeft/d' "$HOME/.config/yami/niri/binds.kdl"; wm action load-config-file; sleep 0.4
read -r x y <<<"$(place_of "$w")"
move $((x + 200)) $((y + 100)); keydown alt; down; glide $((x + 200)) $((y + 100)) $((x + 120)) $((y + 20)); sleep 0.3
shot carry-native; check "title bars are under the windows meanwhile" same "$(layer_of)" Bottom
up; keyup alt; sleep 0.4; shot carry-native-end
check "and on top again afterwards" same "$(layer_of)" Top

# Desk mode and desktop icons in a live niri (sourced by tools/nest.sh): title bars stay on their windows,
# maximize and back, renaming by F2 and from the menu without a click into the field.
# set: {"deskIcons": true, "deskHome": false, "deskTrash": false}
win() { wm --json focused-window | grep -o "\"$1\":\[[^]]*\]" | grep -o "[0-9.-]*,[0-9.-]*" | sed "s/\.[0-9]*//g"; }
pos() { win tile_pos_in_workspace_view; }
size() { win tile_size; }
is() { local got; got="$($1)"; [[ $got == "$2" ]] || { echo "  $1: $got, want $2"; return 1; }; }

other_desk() { if [[ $COMP == niri ]]; then wm action focus-workspace-down; else wm workspace 2; fi >/dev/null; }

# ── icons ──
touch "$HOME/Desktop/aaa.txt"; sleep 0.7
shot desk-0
icon=(56 262)
click "${icon[@]}"; key f2; sleep 0.15; text "bbb"; shot desk-rename; key enter; sleep 0.3
check "F2 renames, the extension stays" test -f "$HOME/Desktop/bbb.txt"
# the menu took the keyboard: the field must take it over by itself
app; sleep 1.2; other_desk; sleep 0.3
click "${icon[@]}" right; sleep 0.25; shot desk-menu
click 150 424; sleep 0.2; text "ccc"; shot desk-rename-menu; key enter; sleep 0.3
check "rename from the menu types at once" test -f "$HOME/Desktop/ccc.txt"
click "${icon[@]}"; key f2; sleep 0.15; text "ddd"; click 700 300; sleep 0.3
check "a click elsewhere accepts the name" test -f "$HOME/Desktop/ddd.txt"
click "${icon[@]}"; key f2; sleep 0.15; text "zzz"; key esc; sleep 0.2
check "Esc keeps the old name" test -f "$HOME/Desktop/ddd.txt"
click "${icon[@]}"; key delete; sleep 0.6; shot desk-trash
check "Delete moves to the trash" test -f "$HOME/.local/share/Trash/files/ddd.txt"

# ── windows (niri only: elsewhere the compositor draws its own title bars) ──
if [[ $COMP == niri ]]; then
  ipc stacking; sleep 0.3; app; sleep 1.3
  wm action set-window-width 500; wm action set-window-height 360; sleep 0.4
  IFS=, read -r x y <<<"$(pos)"
  drag $((x + 200)) $((y - 10)) 40 $((y + 150)); sleep 0.3; shot desk-left
  check "dragged past the left edge, one to one" is pos "-160,$((y + 160))"
  # the spring is off only while the window is in the hand (glide.rs)
  check "windows glide again after a drag" wait_for "grep -q 'window-movement { spring' '$HOME/.config/yami/niri/rules.kdl'"
  IFS=, read -r x y <<<"$(pos)"
  # far above the bar and back a little: window and title bar stop at the bar, then follow at once
  move 60 $((y - 10)); down; move 60 $((y - 200)); move 60 2; move 60 60; sleep 0.1; shot desk-top; up; sleep 0.3
  IFS=, read -r _ top <<<"$(pos)"
  check "stops under the bar with room for the title bar" test "$top" -ge 50
  before="$(pos) $(size)"
  # another point than the release: without motion the compositor keeps the coordinates of the drag
  click 90 $((top - 10)); click 90 $((top - 10)); sleep 0.5; shot desk-max
  check "double click maximizes" test "$(size | cut -d, -f1)" -gt 1200
  click 600 45; click 600 45; sleep 0.5
  check "and brings the window back" test "$(pos) $(size)" = "$before"
  drag 70 $((top - 10)) 700 300; sleep 0.3; before="$(pos) $(size)"
  IFS=, read -r x y <<<"$(pos)"
  drag $((x + 100)) $((y - 10)) 1279 400; sleep 0.5; shot desk-snap
  check "the right edge takes half of the screen" test "$(size | cut -d, -f1)" -lt 660 -a "$(size | cut -d, -f1)" -gt 600
  click 900 45; click 900 45; sleep 0.5
  check "a snapped window returns where it was taken" test "$(pos) $(size)" = "$before"
fi

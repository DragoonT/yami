# Desk mode in a live niri (sourced by tools/nest.sh): the window that gets the focus is the one on top, also when
# one of the two is maximized by the program itself (niri keeps such a window in the tiling, under every floating one).
# set: {"stacking": true, "deskIcons": false}
[[ $COMP == niri ]] || { echo "stack: niri only"; return 0; }
# the colour in the middle of the screen says which window is on top
top() { WAYLAND_DISPLAY="$HOST_WL" grim -g "640,420 1x1" -t ppm - | tail -c3 | od -An -tx1 | tr -d ' \n'; }
on_top() { local i; for ((i = 0; i < 30; i++)); do [[ "$(top)" == "$1" ]] && return 0; sleep 0.05; done; echo "  on top: $(top), want $1"; return 1; }
id_of() { wm --json windows | grep -o "{\"id\":[0-9]*,\"title\":\"[^\"]*\",\"app_id\":\"$1\"" | grep -o '"id":[0-9]*' | cut -d: -f2; }
field() { wm --json windows | tr '{' '\n' | grep -A2 "\"app_id\":\"$1\"" | grep -o "\"$2\":[^,}]*" | head -1 | cut -d: -f2; }
size_of() { wm --json windows | grep -o "\"app_id\":\"$1\".*" | grep -o '"tile_size":\[[^]]*\]' | head -1 | grep -o '[0-9.]*,[0-9.]*'; }
is_size() { local g; g="$(size_of "$1")"; [[ $g == "$2" ]] || { echo "  $1: $g, want $2"; return 1; }; }
paint() { app --class "$1" -o "background=#$2" -o cursor_blink_interval=0 "${@:3}" sh -c 'printf "\033[?25l"; exec sleep 1000'; wait_for "[[ -n \$(id_of $1) ]]" 100; sleep 0.8; }
focus() { wm action focus-window --id "$(id_of "$1")"; sleep 0.45; }

paint red cc0000
ipc maximize; sleep 0.5
check "the first one is maximized" test "$(size_of red | cut -d, -f1)" = 1280.0
paint green 00aa00
small="$(size_of green)"
# what a program does with its own button, and Mod+F in desk mode
wm action maximize-window-to-edges; sleep 1.2
shot stack-0
check "a window maximized by itself is on top" on_top 00aa00
focus red; shot stack-red
check "the focus goes to the first window: it is on top" on_top cc0000
focus green; shot stack-green
check "back to the one maximized by itself: it is on top" on_top 00aa00
for _ in 1 2 3; do focus red; focus green; done
check "and stays right after going back and forth" on_top 00aa00
wm --json windows >"$OUT/windows.json"
max="$(size_of green)"
check "it fills the width exactly" test "${max%,*}" = 1280.0
# the button of the program for the second time: back to where it was
wm action maximize-window-to-edges; sleep 1.2; shot stack-back
check "maximize for the second time brings the window back" is_size green "$small"
wm action maximize-window-to-edges; sleep 1.2
check "and once more fills the same place" is_size green "$max"
# full screen is not a maximized window: it stays, and the way back leads to the same place
wm action fullscreen-window; sleep 1.2
check "full screen stays full screen" test "$(size_of green)" = 1280.0,720.0
focus red; focus green
check "also after a visit to another window" test "$(size_of green)" = 1280.0,720.0
wm action fullscreen-window; sleep 1.2
check "and comes back as it was" is_size green "$max"

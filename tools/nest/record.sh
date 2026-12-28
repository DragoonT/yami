# Screen recording in a live compositor (sourced by tools/nest.sh): the panel under the selection by mouse,
# the countdown, the controls, the light in the bar, the settings tab. YAMI_SHOT=path picks the binary.
# set: {"deskIcons": false}
SHOT_BIN=${YAMI_SHOT:-$(command -v yami-shot)}
[[ -x $SHOT_BIN ]] || { echo "  no yami-shot, nothing to check"; return 0; }
ln -sf "$(realpath "$SHOT_BIN")" "$NEST_DIR/bin/yami-shot"
PATH="$NEST_DIR/bin:$PATH"
glide() { local i n=10; for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); sleep 0.01; done; }
want() { grep -Eq "$1" "$HOME/.config/yami/shot.json"; }
till() { local i; for ((i = 0; i < 100; i++)); do "$@" && return 0; sleep 0.1; done; return 1; }
made() { find "$HOME" -name "*.$1" -size +1k -not -name "*part*" | grep -q .; }
idle() { ! [[ -e $XDG_RUNTIME_DIR/yami-shot-rec ]]; }

"$NEST_DIR/bin/yami-shot" record >"$OUT/record.log" 2>&1 &
sleep 1.2; move 200 160; sleep 0.1; down; glide 200 160 1000 520; sleep 0.1; up; sleep 0.12; shot record-born
sleep 0.6; shot record-panel
click 389 552; sleep 0.06; shot record-slide; sleep 0.4
check "a click on the panel picks the format" want "\"recFormat\": *\"webm\""
click 570 552; sleep 0.3; move 761 552; sleep 0.3; shot record-hover
click 761 552; sleep 1.0; shot record-count; sleep 3.4; shot record-live
check "the bar knows about the recording" test -e "$XDG_RUNTIME_DIR/yami-shot-rec"
move 630 554; sleep 0.3; shot record-pill
click 662 554; sleep 0.15; shot record-save
check "stop makes the file" till made webm
check "nothing is left behind" till idle
sleep 0.5; shot record-done; sleep 2.5
check "the recorder is gone" till bash -c '! pgrep -f "$1 record" >/dev/null' _ "$NEST_DIR/bin/yami-shot"
ipc settings record; sleep 0.9; shot record-tab

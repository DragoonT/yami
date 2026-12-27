# README pictures: files, the screenshot overlay, desk mode, the login screen (tools/readme-media.sh).
play_music; sleep 1; ipc stacking; sleep .3
yami-files "$HOME/Pictures" >/dev/null 2>&1 & pids+=($!)
sleep 1.8; wm action set-window-width 800; wm action set-window-height 480; sleep .5; shot files
yami-view "$HOME/Pictures/ash.png" >/dev/null 2>&1 & pids+=($!)
sleep 1.5; wm action set-window-width 560; wm action set-window-height 340; sleep .5; move 1500 1000; sleep .3
AT=(1500 1000); ipc screenshot area; sleep 1.2; glide 230 110 .3; down; glide 1240 720 .5; up; sleep .6; shot screenshot; key esc; sleep .4
yami-greet shot --lang "$DEMO_LANG" --size 1280x720 -o "$OUT/greet" >/dev/null 2>&1; cp "$OUT/greet/greet-pass.png" "$OUT/login.png"

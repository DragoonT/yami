# A README clip (tools/readme-media.sh).
play_music; sleep 1; ipc stacking; sleep .4; yami-files "$HOME/Pictures" >/dev/null 2>&1 & pids+=($!); sleep 1.8
wm action set-window-width 700; wm action set-window-height 420; sleep .3
yami-view "$HOME/Pictures/ash.png" >/dev/null 2>&1 & pids+=($!); sleep 1.6
wm action set-window-width 560; wm action set-window-height 340; sleep .5; move 960 1000; AT=(960 1000)
record v; sleep .5; glide 640 139 .7; down; glide 1100 420 .7; glide 1918 500 .8; sleep .5; up; sleep .8
glide 700 84 .7; down; glide 500 400 .6; glide 1 500 .7; sleep .5; up; sleep .9
glide 480 84 .5; tap; sleep .06; tap; sleep 1.1; tap; sleep .06; tap; sleep 1; record_stop

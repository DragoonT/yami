# A README clip (tools/readme-media.sh).
play_music; sleep 3; move 1700 600; AT=(1700 600)
record v; sleep .3; ipc settings; sleep 1.3
for t in icons music bar; do ipc "settings $t"; sleep 1.1; [[ $t == icons ]] && { for c in "#c4161c" "#3a9fd0" duo ""; do yami-shell config set iconTone "\"$c\"" >/dev/null; sleep .9; done; }; done; ipc "settings dock"; sleep 1.3; record_stop

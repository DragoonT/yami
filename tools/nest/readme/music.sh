# A README clip (tools/readme-media.sh).
play_music; sleep 3; move 1500 700; AT=(1500 700)
record v; sleep .4; glide 960 26 .6; sleep 1.5; tap; sleep 1.3
for v in city flame ring blocks; do yami-shell config set mediaViz $v >/dev/null; sleep 1.3; [[ $v == flame || $v == blocks ]] || { playerctl next; sleep .7; }; done; sleep .5; record_stop

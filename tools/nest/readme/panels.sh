# README pictures: the desktop, the music window, the launcher, settings (tools/readme-media.sh).
play_music; sleep 2.5; move 1500 760; AT=(1500 760); sleep .4; shot desktop
glide 960 26 .3; tap; glide 1500 760 .3; sleep .8; shot music; click 1500 760; sleep .5
ipc launcher; sleep .8; shot launcher; key esc; sleep .4
ipc settings; sleep .8; shot settings-home
for t in color icons music dock keys shots; do ipc "settings $t"; sleep .7; shot "settings-$t"; done
ipc settings; sleep .4; ipc popup control; sleep .8; shot control

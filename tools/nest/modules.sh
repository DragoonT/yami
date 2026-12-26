# Bar modules by mouse in a live compositor (sourced by tools/nest.sh): carry between rows, a click from the
# grid, a right click and a drop on the grid take away.
# set: {"deskIcons": false, "dock": false, "barLeft": ["launcher"], "barCenter": ["tasks"], "barRight": ["tray", "sep", "clock"]}
glide() { local i n=6; for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); done; }
side() { local got; got=$(python3 -c 'import json,os,sys; print(*json.load(open(os.environ["HOME"] + "/.config/yami/shell.json"))[sys.argv[1]])' "$1"); [[ $got == "$2" ]] || { echo "  $1: $got, want $2"; return 1; }; }
ipc settings bar; sleep 0.7; shot modules-0
move 540 355; down; glide 540 355 740 313; sleep 0.2; shot modules-drag; up; sleep 0.8
check "a chip moves to another row" side barCenter "tasks tray"
move 580 355; down; glide 580 355 700 560; sleep 0.2; shot modules-out; up; sleep 0.8
check "dropped on the grid, it leaves the bar" side barRight "sep"
click 530 271 right; sleep 0.8
check "right click takes a module away" side barLeft ""
shot modules-1

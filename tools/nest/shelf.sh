# set: {"deskIcons": true, "deskHome": false, "deskTrash": false}
# The file shelf in a live compositor (sourced by tools/nest.sh): a file dragged from yami-files and from the
# desktop onto the bar, a drop with a format, a file dragged back out of the shelf, tucking and keys.
P=$HOME/pics; mkdir -p "$P"
pic() { ffmpeg -v error -y -f lavfi -i "testsrc2=size=${2:-1600x1000}:rate=1" -frames:v 1 "$1"; }
glide() { local i n=${5:-14}; for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); sleep 0.02; done; }
wait_file() { local i; for ((i = 0; i < 80; i++)); do [[ -s $1 ]] && return 0; sleep 0.1; done; return 1; }
clean() { ! find "$P" "$HOME/Desktop" -name "*part*" -o -name ".yami*" | grep -q .; }

pic "$P/one.png"; pic "$P/two.png" 900x1400
ipc shelf "$P/one.png"; sleep 0.9; shot shelf-one
key enter; check "Enter makes the file with the first format" wait_file "$P/one.webp"
sleep 1.2; shot shelf-done
key esc; sleep 0.9; shot shelf-tucked
check "the original stays" test -s "$P/one.png"

# ── a file of the desktop ──
pic "$HOME/Desktop/desk.png"; ipc stacking; sleep 1.4; shot shelf-desk

move 56 262; sleep 0.2; down; sleep 0.1; glide 58 262 640 12; sleep 0.5; shot shelf-over
up; sleep 1; shot shelf-drop
click 523 143; check "a click on a drop makes that format" wait_file "$HOME/Desktop/desk.jpg"
sleep 1; key esc; sleep 0.6

# ── a file of another program ──
yami-files "$P" >/dev/null 2>&1 & FM=$!
sleep 2; move 924 150; sleep 0.2; down; sleep 0.1; glide 926 152 640 12; sleep 0.5; shot shelf-over2
up; sleep 1; shot shelf-drop2
# out of the shelf, into the window's empty space
mkdir -p "$P/sub"
click 458 143; check "webp of the file from yami-files" wait_file "$P/two.webp"
sleep 1; shot shelf-done2
move 522 84; sleep 0.2; down; sleep 0.1; glide 524 90 300 500; sleep 0.4; shot shelf-out
up; sleep 0.8
check "a file dragged out of the shelf lands on the desktop" test -s "$HOME/Desktop/two.webp"
check "nothing half-made is left" clean
kill $FM 2>/dev/null; sleep 0.5; shot shelf-end

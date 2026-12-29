# set: {"shelfVideo": "clean", "deskIcons": true, "deskHome": false, "deskTrash": false}
# The file shelf in a live compositor (sourced by tools/nest.sh): a file dragged from yami-files and from the
# desktop onto the bar, a drop with a format, a file dragged back out of the shelf, tucking and keys, cleaning,
# unpacking and a document of pictures.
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

# ── not a format: clean, unpack, pdf ──
ffmpeg -v error -y -f lavfi -i testsrc2=s=640x360:r=25:d=2 -c:v libx264 -pix_fmt yuv420p -metadata location=+55.7500+037.6100/ -metadata artist=Somebody "$P/trip.mp4"
ipc shelf "$P/trip.mp4"; sleep 1.2; shot shelf-tells
key enter; check "a video is cleaned" wait_file "$P/trip-clean.mp4"
sleep 1; shot shelf-cleaned
check "no place and no author in it" bash -c '! grep -aqE "55\.75|Somebody" "$0"' "$P/trip-clean.mp4"
key esc; sleep 0.6
mkdir -p "$P/box"; pic "$P/box/a.png" 64x64; pic "$P/box/b.png" 64x64
bsdtar -a -cf "$P/things.zip" -C "$P/box" a.png b.png
ipc shelf "$P/things.zip"; sleep 1; shot shelf-zip
key enter; check "an archive is unpacked" wait_file "$P/things/b.png"
sleep 1; shot shelf-unpacked; key esc; sleep 0.6
ipc shelf "$P/one.png" "$P/two.png"; sleep 1; shot shelf-two
click 850 186; check "pictures become a document" wait_file "$P/one.pdf"
sleep 1; shot shelf-pdf; key esc; sleep 0.6

# ── a file of the desktop ──
pic "$HOME/Desktop/desk.png"; ipc stacking; sleep 1.4; shot shelf-desk

move 56 262; sleep 0.2; down; sleep 0.1; glide 58 262 640 12; sleep 0.5; shot shelf-over
up; sleep 1; shot shelf-drop
# under Hyprland the drops hang a little further to the right
DX=400; [[ $COMP == hyprland ]] && DX=436
click $DX 143; check "a click on a drop makes that format" wait_file "$HOME/Desktop/desk.jpg"
sleep 1; key esc; sleep 0.6

# ── a file of another program ──
mkdir -p "$P/win"; cp "$P/two.png" "$P/win/"
yami-files "$P/win" >/dev/null 2>&1 & FM=$!
# sway opens the window wider and further to the left
FX=652 TX=300; case $COMP in sway | umbriel) FX=377 TX=50 ;; hyprland) FX=267 ;; esac
FY=145; [[ $COMP == hyprland ]] && FY=115
sleep 2; move $FX $FY; sleep 0.2; down; sleep 0.1; glide $((FX + 2)) $((FY + 2)) 640 12; sleep 0.5; shot shelf-over2
up; sleep 1; shot shelf-drop2
# out of the shelf, onto the desktop
click 372 143; check "webp of the file from yami-files" wait_file "$P/win/two.webp"
sleep 1; shot shelf-done2
# its tiled window covers the whole desktop
[[ $COMP == hyprland ]] && { wm dispatch 'hl.dsp.focus({workspace = "2"})' >/dev/null; sleep 0.8; }
move 522 84; sleep 0.2; down; sleep 0.1; glide 524 90 $TX 500; sleep 0.4; shot shelf-out
up; sleep 0.8
check "a file dragged out of the shelf lands on the desktop" test -s "$HOME/Desktop/two.webp"
check "nothing half-made is left" clean
kill $FM 2>/dev/null; sleep 0.5; shot shelf-end

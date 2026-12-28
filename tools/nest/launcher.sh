# set: {"launcherOrder": "name"}
# The launcher in a live compositor (sourced by tools/nest.sh): search by initials and in the wrong layout,
# starting by number, pins and hiding, and a program that appears, changes and goes while the shell runs.
A=$HOME/.local/share/applications; mkdir -p "$A"
C=${XDG_CONFIG_HOME:-$HOME/.config}
prog() { printf '[Desktop Entry]\nType=Application\nName=%s\nIcon=utilities-terminal\nExec=touch %s\n' "$2" "$HOME/ran-$3" > "$A/$1.desktop"; }
wait_file() { local i; for ((i = 0; i < 40; i++)); do [[ -e $1 ]] && return 0; sleep 0.1; done; return 1; }
wait_conf() { local i; for ((i = 0; i < 40; i++)); do grep -rqs --include='*.json' "$1" "$C" && return 0; sleep 0.1; done; return 1; }
find_app() { ipc launcher; sleep 0.6; text "$1"; sleep 0.4; }

prog zzone "Zebra Quick Xylophone" one
prog zztwo "Терминалка пробная" two
ipc launcher; sleep 0.9; shot launch-open; key esc; sleep 0.4
find_app zqx; shot launch-initials
key enter; check "initials find a program and Enter starts it" wait_file "$HOME/ran-one"
sleep 0.4; find_app nthvbyfkrf; shot launch-layout
key enter; check "a word in the wrong layout finds it too" wait_file "$HOME/ran-two"

# the list on the disk changes under a running shell
sleep 0.4; prog zzone "Zebra Quick Xylophone" three
find_app zqx
# in the nested niri Alt is Mod and never reaches the launcher
if [[ $COMP == sway ]]; then key alt+1; else key enter; fi
check "an edited entry starts its new command" wait_file "$HOME/ran-three"
sleep 0.4; prog zznew "Yonder Quaint Willow" new
find_app yqw; key enter; check "a program installed meanwhile is there" wait_file "$HOME/ran-new"

sleep 0.4; find_app zqx; key ctrl+p; check "Ctrl+P pins" wait_conf zzone
key esc; sleep 0.4; ipc launcher; sleep 0.8; shot launch-pinned; key esc; sleep 0.4
find_app yqw; key ctrl+h; check "Ctrl+H hides" wait_conf zznew
key esc; sleep 0.4; rm -f "$HOME/ran-new"; find_app yqw; shot launch-hidden; key enter; sleep 1
check "a hidden program does not start" test ! -e "$HOME/ran-new"
key esc; sleep 0.3; ipc launcher; sleep 0.6; key ctrl+g; sleep 0.7; shot launch-grid; key ctrl+g; key esc

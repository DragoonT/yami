#!/usr/bin/env bash
# Run the shell in a real compositor nobody sees: a headless sway, with niri nested inside it when asked,
# a throwaway HOME, runtime dir and D-Bus. The live session is never touched, so it is safe at any time.
# Usage:
#   tools/nest.sh [--sway | --hyprland | --umbriel] [--gpu] [--size WxH] [--scale N] [--outputs LIST] [--set JSON] [--bin PATH] [--keep DIR] [--prep FILE] SCRIPT
# --prep: a bash file sourced before the compositor and the shell start (stand-ins in $NEST_DIR/bin, the environment).
# --outputs 3840x2160@2,1920x1080@1: several screens side by side with their scales (sway only: a nested niri
# has one). Coordinates of the mouse and of shot are those of the whole layout, in logical pixels.
# --gpu draws on the graphics card instead of the processor: for smooth video, not for checks.
# SCRIPT is a bash file sourced once the shell answers; its «# set: {…}» line is the default for --set. Helpers:
#   shot NAME            screenshot of the whole output → $OUT/NAME.png
#   record NAME [FPS] | record_stop   video of the output → $OUT/NAME.mkv (lossless, for ffmpeg to cut)
#   app [ARGS…]          open a terminal window (foot, kitty or alacritty)
#   move X Y | click X Y [left|right|middle] | down | up | drag X1 Y1 X2 Y2 | wheel N
#   key [ctrl+shift+…]NAME… | text STR    a virtual keyboard: enter, esc, tab, f2, arrows, letters
#   keydown MOD | keyup MOD   hold a modifier while the mouse moves (alt is Mod in the nested niri)
#   ipc ARGS…            yami-shell msg …     wm ARGS…   niri msg … or swaymsg … (hyprctl …, umbriel …)
#   check NAME CMD…      print ✓ or ✗ and remember the failure for the exit code
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMP=niri SIZE=1280x720 SCALE=1 GPU=0 SET='' BIN="" KEEP="" PREP="" OUTS=""
while (($#)); do
  case $1 in
    --sway) COMP=sway ;;
    # they draw on the graphics card only, so the sway around them does too
    --hyprland) COMP=hyprland GPU=1 ;;
    --umbriel) COMP=umbriel GPU=1 ;;
    --gpu) GPU=1 ;;
    --size) SIZE=$2; shift ;;
    --scale) SCALE=$2; shift ;;
    --outputs) OUTS=$2 COMP=sway; shift ;;
    --set) SET=$2; shift ;;
    --bin) BIN=$(realpath "$2"); shift ;;
    --keep) KEEP=$2; shift ;;
    --prep) PREP=$(realpath "$2"); shift ;;
    -h | --help) sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "nest: unknown option $1" >&2; exit 2 ;;
    *) break ;;
  esac
  shift
done
SCRIPT=${1:?usage: tools/nest.sh [options] SCRIPT}
SCRIPT="$(realpath "$SCRIPT")"
# settings the scenario needs: its own «# set: {…}» line, --set replaces it
[[ -n $SET ]] || SET="$(sed -n 's/^# set: //p' "$SCRIPT" | head -1)"
[[ -n $SET ]] || SET="{}"
for c in sway swaymsg grim dbus-run-session; do command -v $c >/dev/null || { echo "nest: no $c" >&2; exit 2; }; done
case $COMP in hyprland) NEED=Hyprland ;; *) NEED=$COMP ;; esac
command -v "$NEED" >/dev/null || { echo "nest: no $NEED" >&2; exit 2; }
if [[ -z $BIN ]]; then
  BIN="$ROOT/shell/target/debug/yami-shell"
  [[ -x $BIN && $BIN -nt $ROOT/shell/target/release/yami-shell ]] || BIN="$ROOT/shell/target/release/yami-shell"
fi
DEV="$(dirname "$(realpath "$BIN")")/yami-dev"
[[ -x $DEV ]] || DEV="$ROOT/shell/target/release/yami-dev"
[[ -x $BIN && -x $DEV ]] || { echo "nest: build the shell first (cargo build --workspace)" >&2; exit 2; }

NEST_DIR="$(mktemp -d --tmpdir yami-nest.XXXXXX)"
readonly NEST_DIR
OUT="${KEEP:-$NEST_DIR/out}"
mkdir -p "$OUT" "$NEST_DIR/run" "$NEST_DIR/home/.config/yami" "$NEST_DIR/home/.config/niri" "$NEST_DIR/bin" "$NEST_DIR/home/Desktop"
chmod 700 "$NEST_DIR/run"
ln -s "$BIN" "$NEST_DIR/bin/yami-shell"
# the phone service would announce itself to the real network
ln -s "$(command -v true)" "$NEST_DIR/bin/yami-connect"
pids=()
cleanup() {
  # only what this script started: the nested compositor takes its clients with it
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done
  sleep 0.2
  for p in "${pids[@]}"; do kill -9 "$p" 2>/dev/null; done
  # and what the shell started on its own (setsid): known by the runtime dir of this run
  for p in $(pgrep -u "$UID"); do
    grep -qzxF "XDG_RUNTIME_DIR=$NEST_DIR/run" "/proc/$p/environ" 2>/dev/null && [[ $p != "$$" && $p != "$BASHPID" ]] && kill "$p" 2>/dev/null
  done
  rm -rf "$NEST_DIR"
}
trap cleanup EXIT

# YAMI_GREET_LOOK: the real login screen keeps the look of the real shell
export YAMI_GREET_LOOK="$NEST_DIR/greet-look"
export HOME="$NEST_DIR/home" XDG_RUNTIME_DIR="$NEST_DIR/run" PATH="$NEST_DIR/bin:$PATH" LANG="${LANG:-C.UTF-8}"
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman XDG_CURRENT_DESKTOP=sway
if ((GPU)); then WLR_RENDERER=gles2; else export LIBGL_ALWAYS_SOFTWARE=1; fi
unset DISPLAY WAYLAND_DISPLAY NIRI_SOCKET SWAYSOCK I3SOCK HYPRLAND_INSTANCE_SIGNATURE NIRI_CONFIG
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME GTK_USE_PORTAL
mkdir -p "$HOME/.local/share"
[[ -d $ROOT/fonts ]] && ln -s "$ROOT/fonts" "$HOME/.local/share/fonts"
printf '%s\n' "$SET" >"$HOME/.config/yami/shell.json"

# shellcheck source=/dev/null
[[ -z $PREP ]] || . "$PREP"

wait_for() { local i; for ((i = 0; i < ${2:-80}; i++)); do eval "$1" && return 0; sleep 0.05; done; return 1; }

coproc BUS { exec dbus-daemon --session --nofork --print-address=1 2>/dev/null; }
pids+=("$BUS_PID")
read -r DBUS_SESSION_BUS_ADDRESS <&"${BUS[0]}"
export DBUS_SESSION_BUS_ADDRESS

# several screens: from left to right; SIZE becomes the size of the whole layout
[[ -n $OUTS ]] || OUTS="$SIZE@$([[ $COMP == sway ]] && echo "$SCALE" || echo 1)"
IFS=, read -ra SCREENS <<<"$OUTS"
export WLR_HEADLESS_OUTPUTS=${#SCREENS[@]}
OUT_LINES="$(python3 - "${SCREENS[@]}" <<'P'
import sys
x = h = 0
for i, s in enumerate(sys.argv[1:], 1):
    size, _, scale = s.partition("@")
    w, y = map(int, size.split("x"))
    k = float(scale or 1)
    print(f"output HEADLESS-{i} resolution {size} position {x} 0 scale {k:g}")
    x += round(w / k); h = max(h, round(y / k))
print(f"{x}x{h}")
P
)" || { echo "nest: bad --outputs $OUTS" >&2; exit 2; }
((${#SCREENS[@]} > 1)) && SIZE="$(tail -1 <<<"$OUT_LINES")"
{
  sed '$d' <<<"$OUT_LINES"
  echo "default_border none"
  echo "seat seat0 fallback true"
  echo "seat seat0 hide_cursor 0"
  [[ $COMP == sway ]] && echo "bindsym Mod4+F12 nop"
  [[ $COMP != sway ]] && echo "seat seat0 xcursor_theme nest-none 24"
  true
} >"$NEST_DIR/sway.conf"
if [[ $COMP != sway ]]; then
  # niri (and the others inside) draws the pointer itself: the one of the outer sway is a single clear pixel, or a video shows two
  mkdir -p "$HOME/.icons/nest-none/cursors"
  printf 'Xcur\x10\0\0\0\0\0\x01\0\x01\0\0\0\x02\0\xfd\xff\x18\0\0\0\x1c\0\0\0\x24\0\0\0\x02\0\xfd\xff\x18\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0' \
    >"$HOME/.icons/nest-none/cursors/default"
  for c in left_ptr pointer text grab grabbing; do ln -s default "$HOME/.icons/nest-none/cursors/$c"; done
fi
sway -c "$NEST_DIR/sway.conf" >"$OUT/sway.log" 2>&1 &
pids+=($!)
wait_for 'compgen -G "$NEST_DIR/run/sway-ipc.*.sock" >/dev/null && compgen -G "$NEST_DIR/run/wayland-*" >/dev/null' || { cat "$OUT/sway.log"; echo "nest: sway did not start" >&2; exit 1; }
HOST_SOCK="$(compgen -G "$NEST_DIR/run/sway-ipc.*.sock" | head -1)"
HOST_WL="$(basename "$(compgen -G "$NEST_DIR/run/wayland-*" | grep -vE 'lock|restricted' | head -1)")"

if [[ $COMP == niri ]]; then
  [[ -f $HOME/.config/niri/config.kdl ]] || cat >"$HOME/.config/niri/config.kdl" <<'K'
hotkey-overlay { skip-at-startup; }
prefer-no-csd
@OUTPUT@
include optional=true "~/.config/yami/niri/yami.kdl"
K
  sed -i "s/^@OUTPUT@$/output \"winit\" { scale $SCALE; }/" "$HOME/.config/niri/config.kdl"
  WAYLAND_DISPLAY="$HOST_WL" XDG_CURRENT_DESKTOP=niri niri >"$OUT/niri.log" 2>&1 &
  pids+=($!)
  wait_for 'compgen -G "$NEST_DIR/run/niri.*.sock" >/dev/null' 160 || { tail -20 "$OUT/niri.log"; echo "nest: niri did not start" >&2; exit 1; }
  export NIRI_SOCKET="$(compgen -G "$NEST_DIR/run/niri.*.sock" | head -1)" XDG_CURRENT_DESKTOP=niri
  WAYLAND_DISPLAY="$(basename "$(compgen -G "$NEST_DIR/run/wayland-*" | grep -vE 'lock|restricted' | grep -vx "$NEST_DIR/run/$HOST_WL" | head -1)")"
  wm() { niri msg "$@"; }
elif [[ $COMP == hyprland ]]; then
  mkdir -p "$HOME/.config/hypr"
  [[ -f $HOME/.config/hypr/hyprland.lua ]] || printf 'hl.monitor({ output = "", mode = "preferred", position = "0x0", scale = %s })\n' "$SCALE" >"$HOME/.config/hypr/hyprland.lua"
  yami-shell hypr connect >"$OUT/connect.log" 2>&1 || { cat "$OUT/connect.log"; echo "nest: hypr connect failed" >&2; exit 1; }
  # it asks for a newer xdg_wm_base than sway has: a niri without keys of its own stands between them
  printf '%s\n' 'hotkey-overlay { skip-at-startup; }' 'prefer-no-csd' 'cursor { xcursor-theme "nest-none"; }' 'animations { off; }' 'binds { }' \
    'window-rule { open-fullscreen true; }' >"$NEST_DIR/middle.kdl"
  WAYLAND_DISPLAY="$HOST_WL" niri -c "$NEST_DIR/middle.kdl" >"$OUT/niri.log" 2>&1 &
  pids+=($!)
  wait_for '(($(compgen -G "$NEST_DIR/run/wayland-*" | grep -vcE "lock|restricted") > 1))' 160 || { tail -20 "$OUT/niri.log"; echo "nest: niri did not start" >&2; exit 1; }
  MID_WL="$(basename "$(compgen -G "$NEST_DIR/run/wayland-*" | grep -vE 'lock|restricted' | grep -vx "$NEST_DIR/run/$HOST_WL" | head -1)")"
  WAYLAND_DISPLAY="$MID_WL" XDG_CURRENT_DESKTOP=Hyprland Hyprland >"$OUT/hyprland.log" 2>&1 &
  pids+=($!)
  wait_for 'compgen -G "$NEST_DIR/run/hypr/*/.socket.sock" >/dev/null && (($(compgen -G "$NEST_DIR/run/wayland-*" | grep -vcE "lock|restricted") > 2))' 200 || { tail -20 "$OUT/hyprland.log"; echo "nest: Hyprland did not start" >&2; exit 1; }
  HYPRLAND_INSTANCE_SIGNATURE="$(basename "$(dirname "$(compgen -G "$NEST_DIR/run/hypr/*/.socket.sock" | head -1)")")"
  export HYPRLAND_INSTANCE_SIGNATURE XDG_CURRENT_DESKTOP=Hyprland
  WAYLAND_DISPLAY="$(basename "$(compgen -G "$NEST_DIR/run/wayland-*" | grep -vE 'lock|restricted' | grep -vxF -e "$NEST_DIR/run/$HOST_WL" -e "$NEST_DIR/run/$MID_WL" | head -1)")"
  wm() { hyprctl "$@"; }
elif [[ $COMP == umbriel ]]; then
  mkdir -p "$HOME/.config/umbriel"
  [[ -f $HOME/.config/umbriel/config.toml ]] || : >"$HOME/.config/umbriel/config.toml"
  WLR_BACKENDS=wayland WLR_WL_OUTPUTS=1 WAYLAND_DISPLAY="$HOST_WL" umbriel >"$OUT/umbriel.log" 2>&1 &
  UMB_PID=$!
  pids+=("$UMB_PID")
  wait_for '(($(compgen -G "$NEST_DIR/run/wayland-*" | grep -vcE "lock|restricted") > 1))' 200 || { tail -20 "$OUT/umbriel.log"; echo "nest: umbriel did not start" >&2; exit 1; }
  WAYLAND_DISPLAY="$(basename "$(compgen -G "$NEST_DIR/run/wayland-*" | grep -vE 'lock|restricted' | grep -vx "$NEST_DIR/run/$HOST_WL" | head -1)")"
  export XDG_CURRENT_DESKTOP=Umbriel
  UMBRIEL_SOCKET="$(find "$NEST_DIR/run" -type s -name '*umbriel*' | head -1)"
  export UMBRIEL_SOCKET
  wm() { umbriel "$@"; }
else
  export SWAYSOCK="$HOST_SOCK"
  WAYLAND_DISPLAY="$HOST_WL"
  wm() { swaymsg -s "$HOST_SOCK" "$@"; }
fi
export WAYLAND_DISPLAY

ipc() { yami-shell msg "$@"; }
shot() { WAYLAND_DISPLAY="$HOST_WL" grim "$OUT/$1.png"; }
# frames go straight into ffmpeg; the recorder ends when its stdin does
record() {
  mkfifo "$NEST_DIR/rec"
  { WAYLAND_DISPLAY="$HOST_WL" "$DEV" record "${2:-60}" <"$NEST_DIR/rec" 2>"$OUT/$1.rec.log" |
    ffmpeg -v error -y -f rawvideo -pix_fmt rgb24 -s "$SIZE" -r "${2:-60}" -i - -c:v libx264rgb -preset ultrafast -qp 0 "$OUT/$1.mkv"; } &
  REC_PID=$!
  exec {REC_FD}>"$NEST_DIR/rec"
}
record_stop() { exec {REC_FD}>&-; wait "$REC_PID"; rm -f "$NEST_DIR/rec"; }
coproc INPUT { WAYLAND_DISPLAY="$HOST_WL" exec "$DEV" input "$SIZE" 2>>"$OUT/input.log"; }
pids+=("$INPUT_PID")
say() { local r; printf '%s\n' "$*" >&"${INPUT[1]}" && read -r -t 5 r <&"${INPUT[0]}"; }
read -r -t 5 _ <&"${INPUT[0]}" || { cat "$OUT/input.log"; echo "nest: no virtual input" >&2; exit 1; }
move() { say move "$1" "$2"; sleep 0.02; }
down() { say down "${1:-left}"; sleep 0.02; }
up() { say up "${1:-left}"; sleep 0.02; }
click() { move "$1" "$2"; down "${3:-left}"; up "${3:-left}"; sleep 0.05; }
wheel() { say wheel "$1"; }
drag() {
  move "$1" "$2"; down
  local i n=12
  for ((i = 1; i <= n; i++)); do move $(($1 + ($3 - $1) * i / n)) $(($2 + ($4 - $2) * i / n)); done
  up
}
key() { local k; for k in "$@"; do say key "$k"; done; }
text() { say text "$1"; }
keydown() { say keydown "$1"; sleep 0.02; }
keyup() { say keyup "$1"; sleep 0.02; }
app() {
  local t
  for t in foot kitty alacritty; do
    command -v $t >/dev/null || continue
    case $t in kitty) set -- -o allow_remote_control=no "$@" ;; esac
    $t "$@" >"$OUT/$t.log" 2>&1 &
    pids+=($!)
    return 0
  done
  echo "nest: no terminal" >&2; return 1
}
FAILS=0
check() { local n=$1; shift; if "$@"; then printf '✓ %s\n' "$n"; else printf '✗ %s\n' "$n"; FAILS=$((FAILS + 1)); fi; }

if [[ $COMP == hyprland ]]; then
  # yami's part of its config has started the shell already
  wait_for 'SHELL_PID="$(pgrep -u "$UID" -x yami-shell | while read -r p; do grep -qzxF "XDG_RUNTIME_DIR=$NEST_DIR/run" "/proc/$p/environ" 2>/dev/null && echo "$p" && break; done)"; [[ -n $SHELL_PID ]]' 100
else
  yami-shell >"$OUT/shell.log" 2>&1 &
  SHELL_PID=$!
  pids+=("$SHELL_PID")
fi
wait_for 'ipc ping >/dev/null 2>&1' 200 || { tail -20 "$OUT/shell.log"; echo "nest: the shell did not start" >&2; exit 1; }
sleep 0.6
# its first-run hint lies over the screen and takes the first key or click
[[ $COMP == umbriel ]] && { key esc; sleep 0.3; }
# shellcheck source=/dev/null
. "$SCRIPT"
exit $((FAILS > 0))

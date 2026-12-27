#!/usr/bin/env bash
# Pictures and clips of the README (.github/assets), taken in a hidden compositor (tools/nest.sh --gpu) with a
# throwaway home and made-up apps, music, sound devices and files (tools/nest/demo.sh): the live session is
# neither touched nor seen. Clips are animated WebP, silent; the film is an MP4 with a tune made here.
# Usage: tools/readme-media.sh [--wall IMAGE] [--look shell.json] [--bin yami-shell] [--out DIR] [clips] [stills] [encode] [film]
#   --look: take the look of the dock and the icons from this config (never the pinned apps).
#   no part named: all of them. --out keeps the raw recordings (default: ~/.cache/yami/readme-media).
#   YAMI_MODULES_DIR: the built modules; DEMO_ICONS: an icon theme folder to use.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WALL="" LOOK="{}" BIN="$ROOT/shell/target/release/yami-shell" W="${XDG_CACHE_HOME:-$HOME/.cache}/yami/readme-media" PARTS=()
while (($#)); do
  case $1 in
    --wall) WALL="$(realpath "$2")"; shift ;;
    --look) LOOK="$(jq -c 'with_entries(select(.key | test("^(dock|icon)[A-Z]|^dock$")) | select(.key != "dockPins"))' "$2")"; shift ;;
    --bin) BIN="$(realpath "$2")"; shift ;;
    --out) W="$2"; shift ;;
    -h | --help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    clips | stills | encode | film) PARTS+=("$1") ;;
    *) echo "readme-media: what is «$1»?" >&2; exit 2 ;;
  esac
  shift
done
((${#PARTS[@]})) || PARTS=(clips stills encode film)
for c in jq ffmpeg python3; do command -v $c >/dev/null || { echo "readme-media: no $c" >&2; exit 2; }; done
DEST="$ROOT/.github/assets"
CLIPS=(desk wave music snap settings newyear)
mkdir -p "$W"
part() { [[ " ${PARTS[*]} " == *" $1 "* ]]; }

# the look of the set; $1: what the scene changes
look() {
  jq -nc --arg w "$WALL" --arg icons "$(basename "${DEMO_ICONS:-}")" --argjson x "$1" --argjson look "$LOOK" '{
    palette: "ash", lang: "en", wallpaper: $w, iconTheme: $icons, iconVivid: 1.1, wallKanji: false, festive: "off",
    lyricsNet: false, mediaArtNet: false, weatherCity: "", themeApps: [], titlebars: true, barFloat: true, barSplit: true,
    barLeft: ["launcher", "sep", "workspaces", "sep", "tasks"], barCenter: ["media"],
    barRight: ["cpu", "ram", "sep", "vol", "kb", "notif", "clock", "sep", "settings", "power"],
    dock: true, dockHide: "never", dockAnim: "wave", dockSize: 40, dockZoom: 64, dockTrash: true, dockLauncher: false,
    dockPins: ["yami-files", "kitty", "firefox", "steam", "btop", "org.telegram.desktop", "discord", "com.obsproject.Studio", "zed", "gimp"],
    music: {color: "cover", barWidth: 260, hoverLyrics: true},
    widgets: [{id: 1, kind: "clock", on: true, x: 40, y: 60, w: 360, h: 170, frame: false, date: true},
      {id: 2, kind: "scene", on: true, x: 40, y: 360, layout: "vinyl", style: "bars", frame: true, size: "m"}]} * $look * {dockHide: "never", dockTrash: true, dock: true} * $x'
}
take() { # name scene settings
  rm -rf "${W:?}/$1"
  "$ROOT/tools/nest.sh" --gpu --size 1920x1080 --scale 1.5 --bin "$BIN" --prep "$ROOT/tools/nest/demo.sh" --keep "$W/$1" \
    --set "$(look "$3")" "$ROOT/tools/nest/readme/$2.sh" >"$W/$1.log" 2>&1 || { cat "$W/$1.log"; echo "readme-media: $1 failed" >&2; return 1; }
}
both() { local a=$! b; "$@" & b=$!; wait "$a" && wait "$b"; }

CLOCK='"widgets":[{"id":1,"kind":"clock","on":true,"x":40,"y":60,"w":360,"h":170,"frame":false,"date":true}]'
# two at a time: more, and the frames come late
if part clips; then
  take desk desk '{}' & both take wave wave '{"themeWave":true,"wallTone":"tint","wallDim":0.45}'
  take music music '{}' & both take settings settings '{}'
  take snap snap "{$CLOCK}" & both take newyear newyear "{\"festive\":\"on\",\"wallFx\":\"snow\",\"wallFxDensity\":3,$CLOCK}"
fi
if part stills; then
  for l in en ru; do
    export DEMO_LANG=$l
    take "panels-$l" panels "{\"lang\":\"$l\"}" & both take "windows-$l" windows "{\"lang\":\"$l\",$CLOCK}"
  done
fi
if part encode; then
  jobs=()
  for c in "${CLIPS[@]}"; do
    ffmpeg -v error -y -i "$W/$c/v.mkv" -vf "fps=25,scale=1000:-1:flags=lanczos" -c:v libwebp_anim -quality 48 -compression_level 4 -loop 0 -an "$DEST/clip-$c.webp" & jobs+=($!)
  done
  for j in "${jobs[@]}"; do wait "$j"; done
  jobs=()
  for l in en ru; do
    for f in "$W/panels-$l"/*.png "$W/windows-$l"/*.png; do
      ffmpeg -v error -y -i "$f" -c:v libwebp -quality 88 -compression_level 6 "$DEST/$(basename "$f" .png)-$l.webp" & jobs+=($!)
    done
    for j in "${jobs[@]}"; do wait "$j"; done
    jobs=()
  done
fi
if part film; then python3 "$ROOT/tools/nest/readme/film.py" "$ROOT" "$W"; fi

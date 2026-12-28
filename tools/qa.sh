#!/usr/bin/env bash
# Unified QA harness for agents and maintainers: runs code quality, security/unit tests, i18n/docs,
# niri + Hyprland + sway + wlroots validation, offscreen layout checks, and repo cleanliness checks
# without leaving clutter or touching the live session.
# Usage:
#   tools/qa.sh                  release QA suite (safe anytime, never disturbs live session)
#   tools/qa.sh --dev            fast developer inner-loop (debug build, clippy, unit tests, i18n/docs, RU/EN/pt-BR fit)
#   tools/qa.sh --visual [DIR]   also render key UI panels (incl. weather, desktop, titlebar, maskedit, pxicons)
#                                and print a verified PNG manifest for visual inspection
#   tools/qa.sh --full           also run installer dry-run matrix and external module checks
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

VISUAL=0 FULL=0 DEV=0 VDIR=""
while (($#)); do
  case $1 in
    --visual)
      VISUAL=1
      if [[ -n ${2:-} && ${2:-} != --* ]]; then VDIR="$2"; shift; fi
      ;;
    --full) FULL=1 ;;
    --dev) DEV=1 ;;
    -h | --help)
      sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) echo "usage: tools/qa.sh [--dev] [--visual [DIR]] [--full]" >&2; exit 2 ;;
  esac
  shift
done

fail=0
T0="$(date +%s%3N)"
step() { printf '\e[1m── qa: %s\e[0m\n' "$1"; }
bad() { printf '\e[31m✗ %s\e[0m\n' "$1"; fail=1; }
ok() { printf '\e[32m✓ %s\e[0m\n' "$1"; }

# 1. Core check suite
if ((FULL)); then
  "$ROOT/tools/check.sh" || fail=1
elif ((DEV)); then
  "$ROOT/tools/check.sh" --dev || fail=1
else
  "$ROOT/tools/check.sh" --fast || fail=1
fi

# 2. Repo hygiene check: no stray backups, temp files, or executable bit on non-scripts
step "repo cleanliness & binary health"
junk="$(find "$ROOT" -maxdepth 4 \
  -not -path "$ROOT/.git/*" -not -path "$ROOT/shell/target/*" -not -path "$ROOT/dist/*" \
  \( -name '*.bak' -o -name '*.bak-*' -o -name '*.orig' -o -name '*.rej' -o -name '*.tmp' -o -name '*~' \) 2>/dev/null)"
if [[ -n $junk ]]; then
  echo "$junk"
  bad "stray backup/temp files found in workspace"
else
  ok "no stray backups or temp files"
fi

bad_exec="$(find "$ROOT" -maxdepth 3 \
  -not -path "$ROOT/.git/*" -not -path "$ROOT/shell/target/*" \
  -type f -perm /111 \( -name '*.md' -o -name '*.json' -o -name '*.rs' -o -name '*.toml' -o -name '*.kdl' \) 2>/dev/null)"
if [[ -n $bad_exec ]]; then
  echo "$bad_exec"
  bad "unexpected executable bit on non-script files"
else
  ok "file permissions clean"
fi

if ((!DEV)); then
  if [[ -x "$ROOT/shell/target/release/yami-shell" && -x "$ROOT/shell/target/release/yami-agents" ]]; then
    sz_sh="$(stat -c %s "$ROOT/shell/target/release/yami-shell")"
    sz_ag="$(stat -c %s "$ROOT/shell/target/release/yami-agents")"
    ok "$(awk -v a="$sz_sh" -v b="$sz_ag" 'BEGIN { printf "release binaries: yami-shell %.1f MB, yami-agents %.1f MB", a/1048576.0, b/1048576.0 }')"
  fi
fi

# 3. Optional external modules check (--full)
if ((FULL)); then
  MODS="${YAMI_MODULES_DIR:-$([[ -d $ROOT/../yami-modules ]] && printf '%s' "$ROOT/../yami-modules" || printf '%s' "$HOME/Documents/yami-modules")}"
  if [[ -d $MODS/yami-files ]]; then
    step "external modules ($MODS)"
    YAMI_MODULES_DIR="$MODS" "$ROOT/tools/check-modules.sh" || fail=1
  else
    echo "note: external modules not found at $MODS (skipped)"
  fi
fi

# 4. Visual QA pack (--visual [DIR]): render key panels across compositors and looks + verify PNG headers
if ((VISUAL)); then
  step "visual QA pack"
  # only --full builds release: the other modes check the debug build, and a release one may be old
  if ((!FULL)) && [[ -x "$ROOT/shell/target/debug/yami-shell" && -x "$ROOT/shell/target/debug/yami-agents" ]]; then
    BIN="$ROOT/shell/target/debug/yami-shell"
    AG="$ROOT/shell/target/debug/yami-agents"
  else
    BIN="$ROOT/shell/target/release/yami-shell"
    AG="$ROOT/shell/target/release/yami-agents"
  fi
  OUT="${VDIR:-${TMPDIR:-/tmp}/yami-qa-shots}"
  case "$OUT" in "" | / | "$HOME" | "$ROOT" | /*/..* | ..*) echo "qa: refusing unsafe --visual output dir: $OUT" >&2; exit 2 ;; esac
  if [[ -e $OUT ]]; then
    if [[ ! -d $OUT ]] || { [[ -n "$(ls -A "$OUT" 2>/dev/null)" ]] && [[ ! -f "$OUT/.yami-qa-shots" ]]; }; then
      echo "qa: refusing to overwrite non-empty dir without .yami-qa-shots marker: $OUT" >&2
      exit 2
    fi
    rm -rf -- "$OUT"
  fi
  mkdir -p "$OUT/niri" "$OUT/hyprland" "$OUT/sway" "$OUT/wlr" "$OUT/agents-yami" "$OUT/agents-plain"
  : >"$OUT/.yami-qa-shots"
  if [[ -d $ROOT/fonts ]] && [[ "$(fc-match -f '%{family}' Tiny5 2>/dev/null)" != "Tiny5" ]]; then
    cat >"$TMP/fonts.conf" <<EOF
<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <include ignore_missing="yes">/etc/fonts/fonts.conf</include>
  <dir>$ROOT/fonts</dir>
</fontconfig>
EOF
    export FONTCONFIG_FILE="$TMP/fonts.conf"
  fi
  targets=(
    bar launcher power popup:control popup:sound popup:net popup:weather
    settings:color settings:wall settings:windows settings:sound settings:net settings:keys settings:agents
    desktop titlebar maskedit pxicons lock notif dock
  )
  env -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK -u I3SOCK "$BIN" shot "${targets[@]}" --defaults --fit --lang en -o "$OUT/niri" >"$TMP/vis-niri.log" 2>&1 &
  p_niri=$!
  env -u NIRI_SOCKET -u SWAYSOCK -u I3SOCK HYPRLAND_INSTANCE_SIGNATURE=qa "$BIN" shot bar settings:keys settings:windows settings:agents settings:screens settings:bar-ws --defaults --fit --lang en -o "$OUT/hyprland" >"$TMP/vis-hypr.log" 2>&1 &
  p_hypr=$!
  env -u NIRI_SOCKET -u HYPRLAND_INSTANCE_SIGNATURE -u I3SOCK SWAYSOCK=/tmp/sway-qa.sock "$BIN" shot bar settings:keys settings:windows settings:agents settings:screens settings:bar-ws --defaults --fit --lang en -o "$OUT/sway" >"$TMP/vis-sway.log" 2>&1 &
  p_sway=$!
  env -u NIRI_SOCKET -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK -u I3SOCK WAYLAND_DISPLAY=wayland-qa XDG_CURRENT_DESKTOP=labwc:wlroots "$BIN" shot bar settings:keys settings:windows settings:agents settings:screens settings:bar-ws --defaults --fit --lang en -o "$OUT/wlr" >"$TMP/vis-wlr.log" 2>&1 &
  p_wlr=$!
  printf '{"preset":"yami","palette":"ash"}\n' >"$TMP/yami.json"
  printf '{"preset":"plain"}\n' >"$TMP/plain.json"
  YAMI_STYLE="$TMP/yami.json" "$AG" shot --lang en -o "$OUT/agents-yami" >"$TMP/vis-agy.log" 2>&1 &
  p_agy=$!
  YAMI_STYLE="$TMP/plain.json" "$AG" shot --lang en -o "$OUT/agents-plain" >"$TMP/vis-agp.log" 2>&1 &
  p_agp=$!

  wait "$p_niri" && ok "rendered niri panels (${#targets[@]} targets)" || { tail -15 "$TMP/vis-niri.log"; bad "visual niri render failed"; }
  wait "$p_hypr" && ok "rendered Hyprland panels" || { tail -15 "$TMP/vis-hypr.log"; bad "visual Hyprland render failed"; }
  wait "$p_sway" && ok "rendered sway panels" || { tail -15 "$TMP/vis-sway.log"; bad "visual sway render failed"; }
  wait "$p_wlr" && ok "rendered wlroots panels" || { tail -15 "$TMP/vis-wlr.log"; bad "visual wlroots render failed"; }
  { wait "$p_agy" && wait "$p_agp"; } && ok "rendered yami-agents (yami + plain)" || bad "visual yami-agents render failed"

  # Verify every rendered PNG is non-empty, starts with a real PNG signature, and every expected target exists
  png_bad=0 png_count=0
  printf '\nVisual QA manifest (%s):\n' "$OUT"
  while IFS= read -r png; do
    png_count=$((png_count + 1))
    sz="$(stat -c %s "$png")"
    magic="$(od -An -tx1 -N4 "$png" | tr -d ' \n')"
    if [[ $sz -lt 128 || $magic != "89504e47" ]]; then
      printf '  %-44s %7d B  INVALID PNG (%s)\n' "${png#"$OUT"/}" "$sz" "$magic"
      png_bad=1
    else
      printf '  %-44s %7d B\n' "${png#"$OUT"/}" "$sz"
    fi
  done < <(find "$OUT" -type f -name '*.png' | sort)
  for t in "${targets[@]}"; do
    want="$OUT/niri/${t//:/-}.png"
    if [[ ! -s $want ]]; then
      printf '  MISSING: %s\n' "${want#"$OUT"/}"
      png_bad=1
    fi
  done
  if ((png_count == 0)); then
    bad "no PNGs rendered in visual output"
  elif ((png_bad)); then
    bad "corrupt, empty or missing PNG found in visual output"
  fi
fi

echo
total="$(awk -v ms="$(($(date +%s%3N) - T0))" 'BEGIN { printf "%.1fs", ms/1000.0 }')"
if ((fail)); then
  printf '\e[31mqa: FAILED (%s)\e[0m\n' "$total"
  exit 1
fi
printf '\e[32mqa: all good (%s)\e[0m\n' "$total"

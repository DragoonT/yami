#!/usr/bin/env bash
# Fast, factual pre-commit and developer check suite:
#   tools/check.sh          full CI-equivalent check (release build, clippy -D warnings, unit tests,
#                           i18n + docs, 8-lang + compositor shot --fit --dry, configs, installer dry runs)
#   tools/check.sh --fast   before a commit: the same on the debug build (no release LTO rebuild),
#                           without the installer dry-run matrix
#   tools/check.sh --dev    inner loop: like --fast, but RU/EN/pt-BR and Hyprland renders only
# Prints one line per step; a failed step shows its own errors, repeated ones once.
# Touches nothing outside the repo and a temp dir.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

MODE="full"
case "${1:-}" in
  --fast) MODE="fast" ;;
  --dev) MODE="dev" ;;
  "" ) ;;
  -h | --help)
    sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  *) echo "usage: tools/check.sh [--fast | --dev]" >&2; exit 2 ;;
esac

fail=0
T0="$(date +%s%3N)"
STEP_T0="$T0"
elapsed_ms() { printf '%s' "$(($(date +%s%3N) - $1))"; }
fmt_ms() { awk -v ms="$1" 'BEGIN { printf "%.1fs", ms/1000.0 }'; }
step() { STEP_T0="$(date +%s%3N)"; printf '\e[1m── %s\e[0m\n' "$1"; }
bad() { printf '\e[31m✗ %s\e[0m \e[2m(%s)\e[0m\n' "$1" "$(fmt_ms "$(elapsed_ms "$STEP_T0")")"; fail=1; }
ok() { printf '\e[32m✓ %s\e[0m \e[2m(%s)\e[0m\n' "$1" "$(fmt_ms "$(elapsed_ms "$STEP_T0")")"; }

# fast linker when available (mold → lld)
if [[ -z ${CARGO_ENCODED_RUSTFLAGS:-} ]]; then
  for _ld in mold lld; do
    if command -v "ld.$_ld" >/dev/null 2>&1 || command -v "$_ld" >/dev/null 2>&1; then
      if "${CC:-cc}" "-fuse-ld=$_ld" -Wl,--version -o /dev/null >/dev/null 2>&1; then
        export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C link-arg=-fuse-ld=$_ld"
        break
      fi
    fi
  done
fi
[[ -z ${RUSTC_WRAPPER:-} ]] && command -v sccache >/dev/null 2>&1 && export RUSTC_WRAPPER=sccache

# Ensure Tiny5/DotGothic16 from $ROOT/fonts are visible to fontconfig even on machines without them installed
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

# shell scripts are checked next to the first compile step: reported in step 4
shopt -s nullglob
scripts=("$ROOT"/install.sh "$ROOT"/installer/*.sh "$ROOT"/installer/lang/*.sh "$ROOT"/tools/*.sh "$ROOT"/tools/nest/*.sh "$ROOT"/tools/release-test/*.sh "$ROOT"/packaging/*.sh)
shopt -u nullglob
lint() {
  local f bad=0
  for f in "${scripts[@]}"; do
    bash -n "$f" || { echo "syntax: ${f#"$ROOT"/}"; bad=1; }
  done
  if ((bad == 0)) && command -v shellcheck >/dev/null; then
    printf '%s\0' "${scripts[@]}" | xargs -0 -n 8 -P 4 shellcheck -S error -x -s bash || bad=1
  fi
  return "$bad"
}
lint >"$TMP/lint.log" 2>&1 &
lint_pid=$!

# 1. Clippy (-D warnings across all targets & workspace crates)
step "clippy (-D warnings)"
if cargo clippy --locked --workspace --all-targets --manifest-path "$ROOT/shell/Cargo.toml" -- -D warnings >"$TMP/clippy.log" 2>&1; then
  ok "clippy (0 warnings)"
else
  grep -E '^(error|warning|  -->)' "$TMP/clippy.log" | head -30
  bad "clippy failed"
fi

# 2. Unit tests (debug profile reuses clippy incremental artifacts — fast and thorough)
step "unit tests"
if cargo test --locked --workspace --manifest-path "$ROOT/shell/Cargo.toml" >"$TMP/test.log" 2>&1; then
  passed="$(grep -oE '[0-9]+ passed' "$TMP/test.log" | awk '{s+=$1} END {print s+0}')"
  ok "cargo test ($passed passed, 0 failed)"
else
  # only what failed: panics and compile errors, without the list of passed tests
  { sed -n '/^failures:$/,/^test result/p' "$TMP/test.log"; grep -E -A6 '^error' "$TMP/test.log"; } | grep -v '^$\|RUST_BACKTRACE' | head -40
  bad "cargo test failed"
fi

if [[ $MODE != "dev" ]]; then
  # Package-managed feature gate (Nix / distro builds: updater disabled)
  if cargo test --locked -p yami-shell --features package-managed --quiet --manifest-path "$ROOT/shell/Cargo.toml" package_manager_owns_updates >"$TMP/managed.log" 2>&1; then
    ok "package-managed feature test"
  else
    tail -20 "$TMP/managed.log"
    bad "cargo test --features package-managed"
  fi
fi

# 3. Build binaries (debug for --dev and --fast: clippy and the tests have warmed it up; release in full)
if [[ $MODE != "full" ]]; then
  step "build (debug)"
  out="$(cargo build --locked --workspace --message-format short --manifest-path "$ROOT/shell/Cargo.toml" 2>&1)"
  rc=$?
  BIN_DIR="$ROOT/shell/target/debug"
else
  step "build (release)"
  out="$(cargo build --release --locked --workspace --message-format short --manifest-path "$ROOT/shell/Cargo.toml" 2>&1)"
  rc=$?
  BIN_DIR="$ROOT/shell/target/release"
fi
if [[ $rc -ne 0 ]]; then
  printf '%s\n' "$out" | grep -E '^(error|.*: error)' | head -20
  bad "build failed"
elif grep -q 'warning:' <<<"$out"; then
  grep 'warning:' <<<"$out" | grep -v 'generated [0-9]* warning' | head -20
  bad "build has warnings"
else
  ok "build (${MODE})"
fi
BIN="$BIN_DIR/yami-shell"
AG="$BIN_DIR/yami-agents"
DEV="$BIN_DIR/yami-dev"

# 4. Versions, static i18n, bilingual EN/RU docs, and shell scripts (run quickly in one phase)
step "versions, i18n, docs & scripts"
want="$(cat "$ROOT/VERSION")"
vbad=0
for f in "$ROOT"/shell/Cargo.toml "$ROOT"/shell/*/Cargo.toml; do
  [[ -f $f ]] || continue
  [[ $f == */shell/px/Cargo.toml ]] && continue
  v="$(sed -n '0,/^version = "\(.*\)"/s//\1/p' "$f")"
  [[ $v == "$want" ]] || { echo "${f#"$ROOT"/}: $v, VERSION: $want"; vbad=1; }
done
((vbad)) && bad "crate versions differ from VERSION ($want)" || ok "versions ($want)"

"$DEV" check-i18n >"$TMP/i18n.log" 2>&1 && ok "static i18n" || { cat "$TMP/i18n.log"; bad "static i18n"; }
"$DEV" check-docs >"$TMP/docs.log" 2>&1 && ok "docs EN/RU lockstep" || { cat "$TMP/docs.log"; bad "docs EN/RU (yami-dev check-docs)"; }

sbad=0
wait "$lint_pid" || sbad=1
cat "$TMP/lint.log"
((sbad)) && bad "shell scripts" || ok "scripts (${#scripts[@]} files clean)"

if [[ -x $ROOT/tools/check.local.sh ]]; then
  "$ROOT/tools/check.local.sh" || bad "tools/check.local.sh"
fi

# 5. Offscreen layout & translation renders (--dry skips PNG disk writes, 5-10x faster, same full pixel render + --fit audit)
step "offscreen UI renders (--fit --dry)"
if [[ $MODE == "dev" ]]; then
  langs=(ru en pt-BR)
else
  langs=(ru en pt-BR es de fr uk pl)
fi

if [[ -x $BIN ]]; then
  pids=() tags=()
  for lang in "${langs[@]}"; do
    "$BIN" shot --defaults --fit --dry --lang "$lang" >"$TMP/fit-$lang.log" 2>&1 &
    pids+=("$!")
    tags+=("$lang")
  done
  # the smooth style has fonts and boxes of its own: the longest languages are enough
  for lang in ru de; do
    "$BIN" shot --defaults --smooth --fit --dry --lang "$lang" >"$TMP/fit-smooth-$lang.log" 2>&1 &
    pids+=("$!")
    tags+=("smooth-$lang")
  done
  # Compositor UI checks (Hyprland, sway, wlroots)
  env -u NIRI_SOCKET -u SWAYSOCK -u I3SOCK HYPRLAND_INSTANCE_SIGNATURE=qa "$BIN" shot --defaults --fit --dry --lang en >"$TMP/fit-hypr.log" 2>&1 &
  pids+=("$!")
  tags+=("hyprland-en")
  if [[ $MODE != "dev" ]]; then
    env -u NIRI_SOCKET -u HYPRLAND_INSTANCE_SIGNATURE -u I3SOCK SWAYSOCK=/tmp/sway-qa.sock "$BIN" shot --defaults --fit --dry --lang en >"$TMP/fit-sway.log" 2>&1 &
    pids+=("$!")
    tags+=("sway-en")
    env -u NIRI_SOCKET -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK -u I3SOCK WAYLAND_DISPLAY=wayland-qa XDG_CURRENT_DESKTOP=labwc:wlroots "$BIN" shot --defaults --fit --dry --lang en >"$TMP/fit-wlr.log" 2>&1 &
    pids+=("$!")
    tags+=("wlr-en")
  fi

  # Also run yami-agents shots in parallel with yami-shell!
  printf '{"preset":"plain"}\n' >"$TMP/plain.json"
  printf '{"preset":"yami","palette":"ash"}\n' >"$TMP/yami.json"
  ag_pids=() ag_tags=()
  if [[ -x $AG ]]; then
    for look in plain yami; do
      for lang in "${langs[@]}"; do
        YAMI_STYLE="$TMP/$look.json" "$AG" shot --lang "$lang" -o "$TMP/ag-$look-$lang" >"$TMP/ag-$look-$lang.log" 2>&1 &
        ag_pids+=("$!")
        ag_tags+=("$look-$lang")
      done
    done
  fi

  fit=0
  for i in "${!pids[@]}"; do
    tag="${tags[$i]}"
    log="$TMP/fit-${tag%-en}.log"
    [[ $tag == hyprland-en ]] && log="$TMP/fit-hypr.log"
    if ! wait "${pids[$i]}"; then
      grep -E "layout:|untranslated|shot:" "$log" | head -12 | sed "s/$/\t[$tag]/" >>"$TMP/fit-bad"
      fit=1
    fi
  done
  # one line per problem, with every run it was seen in
  ((fit)) && awk -F'\t' '{ if (!($1 in t)) o[++n] = $1; t[$1] = t[$1] " " $2 } END { for (i = 1; i <= n; i++) print o[i] " " t[o[i]] }' "$TMP/fit-bad"
  ((fit)) && bad "yami-shell shot --fit --dry" || ok "yami-shell shot --fit --dry (${#tags[@]} runs)"

  ag=0
  for i in "${!ag_pids[@]}"; do
    if ! wait "${ag_pids[$i]}"; then
      tail -5 "$TMP/ag-${ag_tags[$i]}.log"
      ag=1
    fi
  done
  if [[ -x $AG ]]; then
    ((ag)) && bad "yami-agents shot" || ok "yami-agents shot (${#ag_tags[@]} runs)"
  else
    bad "yami-agents binary missing"
  fi
else
  bad "yami-shell binary missing"
fi

# 6. Compositor configs & CLI smoke
step "compositor configs & CLI smoke"
box_base=(env -u DBUS_SESSION_BUS_ADDRESS -u NIRI_CONFIG -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK YAMI_GREET_LOOK=/nonexistent XDG_CONFIG_HOME= XDG_STATE_HOME= XDG_CACHE_HOME= XDG_DATA_HOME= NIRI_SOCKET= WAYLAND_DISPLAY=)
ch="$TMP/cli-home"
mkdir -p "$ch"
if "${box_base[@]}" HOME="$ch" XDG_RUNTIME_DIR="$ch" "$BIN" --version >/dev/null \
  && "${box_base[@]}" HOME="$ch" XDG_RUNTIME_DIR="$ch" "$BIN" help >/dev/null \
  && "${box_base[@]}" HOME="$ch" XDG_RUNTIME_DIR="$ch" "$BIN" config check >/dev/null \
  && "${box_base[@]}" HOME="$ch" XDG_RUNTIME_DIR="$ch" "$BIN" config kdl >/dev/null \
  && "${box_base[@]}" HOME="$ch" XDG_RUNTIME_DIR="$ch" "$BIN" binds print >/dev/null; then
  ok "CLI smoke (version, help, config check/kdl, binds print)"
else
  bad "CLI smoke tests failed"
fi

if command -v niri >/dev/null; then
  h="$TMP/niri-home"
  box=("${box_base[@]}" HOME="$h" XDG_RUNTIME_DIR="$h")
  mkdir -p "$h"
  if "${box[@]}" "$BIN" niri connect >/dev/null && "${box[@]}" "$BIN" niri write && "${box[@]}" niri validate -c "$h/.config/niri/config.kdl" >/dev/null 2>&1; then
    printf '// mine\ninput {\n}\nbinds {\n    Mod+Space { spawn "true"; }\n}\n' >"$h/.config/niri/config.kdl"
    if "${box[@]}" "$BIN" niri connect >/dev/null && grep -q "yami/niri/yami.kdl" "$h/.config/niri/config.kdl" && "${box[@]}" niri validate -c "$h/.config/niri/config.kdl" >/dev/null 2>&1; then
      ok "niri: default + user config validate"
    else
      bad "niri validate: user config with yami include"
    fi
  else
    bad "niri validate: starting config"
  fi
fi

hh="$TMP/hypr-home"
mkdir -p "$hh/.config/hypr"
printf -- '-- user hyprland.lua\n' >"$hh/.config/hypr/hyprland.lua"
hbox=("${box_base[@]}" HOME="$hh" XDG_RUNTIME_DIR="$hh")
if "${hbox[@]}" "$BIN" hypr connect >/dev/null \
  && "${hbox[@]}" "$BIN" hypr write >/dev/null \
  && grep -q 'yami/hypr/yami.lua' "$hh/.config/hypr/hyprland.lua" \
  && [[ -s $hh/.config/yami/hypr/yami.lua && -s $hh/.config/yami/hypr/binds.lua && -s $hh/.config/yami/hypr/rules.lua && -s $hh/.config/yami/hypr/yami.conf ]]; then
  lua_ok=1
  if command -v luac >/dev/null 2>&1; then
    for lf in "$hh/.config/yami/hypr"/*.lua; do
      luac -p "$lf" || { bad "luac syntax: ${lf##*/}"; lua_ok=0; }
    done
  fi
  ((lua_ok)) && ok "Hyprland: connect + Lua & legacy configs valid"
else
  bad "Hyprland: hypr connect / hypr write failed"
fi

# 7. Installer dry-run matrix (full mode only, runs in parallel batches)
if [[ $MODE == "full" ]]; then
  step "installer dry run (throwaway HOME)"
  dry_run() {
    local idx="$1" label="$2" wm="${3:-niri}"; shift 3
    local h="$TMP/dry-home-$idx"
    mkdir -p "$h"
    if env -u DBUS_SESSION_BUS_ADDRESS HOME="$h" NIRI_SOCKET='' HYPRLAND_INSTANCE_SIGNATURE='' SWAYSOCK='' \
      XDG_CONFIG_HOME='' XDG_CACHE_HOME='' XDG_STATE_HOME='' XDG_DATA_HOME='' YAMI_WM="$wm" \
      timeout 60 "$ROOT/install.sh" --yes --dry-run --no-anim --lang en "$@" >"$TMP/dry-$idx.log" 2>&1; then
      return 0
    else
      echo "[$label]"
      tail -15 "$TMP/dry-$idx.log"
      return 1
    fi
  }
  dry_cases=(
    "--no-sudo (niri)|niri|--no-sudo"
    "default (niri)|niri|"
    "--update (niri)|niri|--update"
    "--full (niri)|niri|--full"
    "--apply files shot connect|niri|--apply|files shot connect"
    "--lang pt-BR --no-sudo|niri|--lang|pt-BR|--no-sudo"
    "--lang de --full|niri|--lang|de|--full"
    "Hyprland (--no-sudo)|hyprland|--no-sudo"
    "sway (--no-sudo)|sway|--no-sudo"
  )
  dpids=() dlabels=()
  for i in "${!dry_cases[@]}"; do
    IFS='|' read -r -a parts <<<"${dry_cases[$i]}"
    lbl="${parts[0]}"
    wm="${parts[1]}"
    args=()
    for ((j = 2; j < ${#parts[@]}; j++)); do
      [[ -n ${parts[$j]} ]] && args+=("${parts[$j]}")
    done
    dry_run "$i" "$lbl" "$wm" "${args[@]}" &
    dpids+=("$!")
    dlabels+=("$lbl")
  done
  dbad=0
  for i in "${!dpids[@]}"; do
    wait "${dpids[$i]}" || dbad=1
  done
  ((dbad)) && bad "installer dry-run matrix" || ok "installer dry-run matrix (${#dry_cases[@]} scenarios)"
fi

echo
total="$(fmt_ms "$(elapsed_ms "$T0")")"
if ((fail)); then
  printf '\e[31mcheck: FAILED (%s)\e[0m\n' "$total"
  exit 1
fi
printf '\e[32mcheck: all good (%s)\e[0m\n' "$total"

# Run with --size 1600x900. The common log: the shell writes it, `yami log` reads it, the settings page shows it, "clear" empties it.
# set: {"welcomed": true}
LOG="${XDG_STATE_HOME:+$XDG_STATE_HOME/yami/log/shell.log}"; LOG="${LOG:-$HOME/.local/state/yami/log/shell.log}"
ylog() { "$BIN" log "$@"; }
has() { ylog -n 2000 | grep -qF -- "$1"; }
hasnt() { ! has "$1"; }
check "the log file is there" test -s "$LOG"
check "private" test "$(stat -c %a "$LOG")" = 600
check "the start is written down" has "start"
check "a debug line is not written by itself" hasnt "launcher"
ylog debug on >/dev/null
sleep 5.5
ipc launcher; sleep 0.5; ipc launcher; sleep 0.3
check "with debug on a command is" has "launcher"
check "levels are filtered" bash -c "! '$BIN' log --level warn | grep -q ' debug '"
check "a wrong level is refused" bash -c "! '$BIN' log --level loud 2>/dev/null"
ipc settings logs; sleep 1.5
shot log-page
ylog clear >/dev/null
check "cleared" hasnt "start:"
sleep 1.5
shot log-cleared
# the buttons of the page, at --size 1600x900
press() { click "$1" "$2"; sleep 0.5; }
ipc stacking; sleep 2; press 801 274; shot log-saved
check "the page saves what it shows" bash -c "grep -q stacking '$HOME'/yami-log-*.txt"
press 1165 306; move 800 700; sleep 0.2; shot log-hold; ipc stacking; sleep 2.5; shot log-paused
check "new lines wait while it is paused" bash -c "! cmp -s '$OUT/log-hold.png' '$OUT/log-paused.png'"
press 880 414; sleep 0.3; shot log-top
check "a press on their count shows them" bash -c "! cmp -s '$OUT/log-top.png' '$OUT/log-paused.png'"
press 1117 274; shot log-sure
check "one press on clear only asks" has "stacking"
press 1117 274; sleep 1.5; shot log-wiped
check "the second one clears" hasnt "stacking"
ylog debug off >/dev/null
check "nothing of the system journal is left either" test "$(ylog -n 2000 | grep -c ' niri \| pipewire \| portal ')" -lt 3
ylog -o "$OUT/saved.txt" >/dev/null
check "saved to a file" test -f "$OUT/saved.txt"
ipc stacking; sleep 1.5
check "a changed setting is written with its value" has "stacking "
check "words are found" bash -c "'$BIN' log --grep 'settings stacking' | grep -q →"
check "a wrong time is refused" bash -c "! '$BIN' log --since soon 2>/dev/null"

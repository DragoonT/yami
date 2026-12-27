# The common log: the shell writes it, `yami log` reads it, the settings page shows it, "clear" empties it.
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
ipc settings; sleep 0.3
ylog debug off >/dev/null

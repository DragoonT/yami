# Leaks: opens and closes every panel many times and compares private memory after a warm-up round and at the end
# (sourced by tools/nest.sh). A cache may settle; growth per round must not.
anon() { awk '/^Private_Dirty|^Swap:/ {s += $2} END {print s}' "/proc/$SHELL_PID/smaps_rollup"; }
fds() { find "/proc/$SHELL_PID/fd" -mindepth 1 | wc -l; }
threads() { find "/proc/$SHELL_PID/task" -mindepth 1 -maxdepth 1 | wc -l; }
round() {
  local p
  for p in settings launcher clipboard emoji power; do ipc "$p" >/dev/null; sleep 0.12; ipc "$p" >/dev/null; sleep 0.05; done
  for p in 20 120 700 940 1190; do click "$p" 15; sleep 0.1; key esc; done
}
for _ in 1 2 3 4; do round; done; sleep 1
m0="$(anon)" f0="$(fds)" t0="$(threads)"
for _ in 1 2 3 4 5 6 7 8 9 10; do round; done; sleep 1
m1="$(anon)" f1="$(fds)" t1="$(threads)"
echo "  private $m0 → $m1 kB, fds $f0 → $f1, threads $t0 → $t1"
check "memory settles (under 300 kB a round)" test $((m1 - m0)) -lt 3000
check "no descriptors or threads left behind" test "$f1" -le $((f0 + 2)) -a "$t1" -le $((t0 + 2))

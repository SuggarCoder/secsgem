#!/bin/sh
# Measure the memory of a running equipment process while a host talks to it.
#
# On the target board (e.g. RISC-V 64, needs only a POSIX shell and /proc):
#
#   ./oven_equipment --passive --port 5000 --programs ./recipes --seconds 600 &
#   ./measure_memory.sh $! 120
#
# and run a host against it from another machine (interop/oven_host.py --address <board> or
# examples/oven_host). Compare with the Python equipment measured the same way:
#
#   python3 interop/oven_equipment.py ... &
#   ./measure_memory.sh $! 120
#
# Prints RSS (resident) every 5 seconds and the peak (VmHWM) at the end.
# Usage: measure_memory.sh PID [SECONDS]
set -eu

pid="$1"
seconds="${2:-60}"
status="/proc/$pid/status"

[ -r "$status" ] || { echo "process $pid not found" >&2; exit 1; }

value() {
    awk -v key="$1:" '$1 == key { print $2 }' "$status"
}

elapsed=0
while [ "$elapsed" -lt "$seconds" ] && [ -r "$status" ]; do
    echo "t=${elapsed}s VmRSS=$(value VmRSS) kB RssAnon=$(value RssAnon) kB threads=$(value Threads)"
    sleep 5
    elapsed=$((elapsed + 5))
done

if [ -r "$status" ]; then
    echo "peak VmHWM=$(value VmHWM) kB, VmRSS=$(value VmRSS) kB, RssAnon=$(value RssAnon) kB"
fi

#!/usr/bin/env bash
# Interoperability test between this Rust port and the original Python secsgem library.
#
#   1. Python host (interop/oven_host.py)  ->  Rust equipment (examples/oven_equipment.rs)
#   2. Rust host (examples/oven_host.rs)   ->  Python equipment (interop/oven_equipment.py)
#
# The Python library is taken from the last Python commit of this repository (PYTHON_REF), so the
# checkout needs the git history (actions/checkout with fetch-depth: 0).
#
# Requirements: cargo, git, python3 (>= 3.8) with venv. Usage: interop/run.sh
#
# OVEN_EQUIPMENT / OVEN_HOST replace the Rust examples by other commands, e.g. a cross compiled
# binary run in an emulator:
#   OVEN_EQUIPMENT="qemu-riscv64-static target/riscv64gc-unknown-linux-musl/release/examples/oven_equipment" \
#   OVEN_HOST="qemu-riscv64-static target/riscv64gc-unknown-linux-musl/release/examples/oven_host" \
#   interop/run.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PYTHON_REF="${PYTHON_REF:-59a5242}"
WORK="${INTEROP_WORK:-$ROOT/target/interop}"
PYTHON="${PYTHON:-python3}"
PORT1="${PORT1:-15101}"
PORT2="${PORT2:-15102}"

mkdir -p "$WORK"
cd "$ROOT"

if [ -z "${OVEN_EQUIPMENT:-}" ] || [ -z "${OVEN_HOST:-}" ]; then
    echo "== building Rust examples"
    cargo build --quiet --example oven_equipment --example oven_host
fi
OVEN_EQUIPMENT="${OVEN_EQUIPMENT:-$ROOT/target/debug/examples/oven_equipment}"
OVEN_HOST="${OVEN_HOST:-$ROOT/target/debug/examples/oven_host}"

echo "== preparing Python secsgem ($PYTHON_REF)"
rm -rf "$WORK/python"
mkdir -p "$WORK/python"
git archive "$PYTHON_REF" secsgem | tar -x -C "$WORK/python"
# the venv may be stale (e.g. restored from a build cache), check that it works
if ! "$WORK/venv/bin/python" -c "import dateutil, serial, yaml, jsonschema" 2>/dev/null; then
    rm -rf "$WORK/venv"
    "$PYTHON" -m venv "$WORK/venv"
    "$WORK/venv/bin/pip" install --quiet --disable-pip-version-check \
        python-dateutil pyserial pyyaml jsonschema
fi
export PYTHONPATH="$WORK/python"
PY="$WORK/venv/bin/python"

rm -rf "$WORK/recipes"
mkdir -p "$WORK/recipes"
printf 'T=180;t=3600' > "$WORK/recipes/BAKE_180"

failed=0

echo "== 1. Python host -> Rust equipment"
$OVEN_EQUIPMENT --port "$PORT1" --programs "$WORK/recipes" --seconds 90 \
    > "$WORK/rust_equipment.log" 2>&1 &
equipment=$!
if timeout 90 "$PY" interop/oven_host.py --port "$PORT1"; then
    echo "-- passed"
else
    echo "-- FAILED (Rust equipment log: $WORK/rust_equipment.log)"
    failed=1
fi
kill "$equipment" 2>/dev/null || true
wait "$equipment" 2>/dev/null || true

echo "== 2. Rust host -> Python equipment"
(cd interop && exec "$PY" oven_equipment.py --port "$PORT2" --seconds 90) \
    > "$WORK/python_equipment.log" 2>&1 &
equipment=$!
if timeout 90 $OVEN_HOST --port "$PORT2"; then
    echo "-- passed"
else
    echo "-- FAILED (Python equipment log: $WORK/python_equipment.log)"
    failed=1
fi
kill "$equipment" 2>/dev/null || true
wait "$equipment" 2>/dev/null || true

if [ "$failed" -ne 0 ]; then
    echo "== interoperability test FAILED"
    exit 1
fi
echo "== interoperability test passed"

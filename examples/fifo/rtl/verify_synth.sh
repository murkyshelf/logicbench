#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$SCRIPT_DIR/build"
mkdir -p "$BUILD_DIR"

for tool in yosys iverilog vvp diff; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "ERROR: Required tool '$tool' not found in PATH." >&2
        exit 1
    fi
done


PRE_SIM="$BUILD_DIR/pre_synth.vvp"
POST_SIM="$BUILD_DIR/post_synth.vvp"
SYNTH_V="$BUILD_DIR/synth_elastic_fifo.v"
PRE_TRACE="$BUILD_DIR/pre_synth.trace"
POST_TRACE="$BUILD_DIR/post_synth.trace"

echo "[1/4] Compiling and running pre-synthesis simulation..."
iverilog -g2005 -Wall -o "$PRE_SIM" \
    "$SCRIPT_DIR/elastic_fifo.v" \
    "$SCRIPT_DIR/tb_elastic_fifo.v"
PRE_OUT="$(vvp "$PRE_SIM" +TRACE_FILE="$PRE_TRACE")"
echo "$PRE_OUT"
echo "$PRE_OUT" | grep -q "^PASS:"

echo "[2/4] Synthesizing elastic_fifo_1entry with Yosys..."
yosys -q -p "read_verilog \"$SCRIPT_DIR/elastic_fifo.v\"; synth -top elastic_fifo_1entry; write_verilog -noattr \"$SYNTH_V\""

echo "[3/4] Compiling and running post-synthesis simulation..."
iverilog -g2005 -o "$POST_SIM" \
    "$SYNTH_V" \
    "$SCRIPT_DIR/tb_elastic_fifo.v"
POST_OUT="$(vvp "$POST_SIM" +TRACE_FILE="$POST_TRACE")"
echo "$POST_OUT"
echo "$POST_OUT" | grep -q "^PASS:"

echo "[4/4] Comparing pre-synthesis and post-synthesis vector traces..."
test -s "$PRE_TRACE"
diff -u "$PRE_TRACE" "$POST_TRACE"

echo "SUCCESS: Pre- and post-synthesis simulations passed with identical traces."

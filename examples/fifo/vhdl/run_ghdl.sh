#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FIFO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

if ! command -v ghdl >/dev/null 2>&1; then
    echo "Error: ghdl is not installed or not in PATH." >&2
    exit 1
fi

WORKDIR="$(mktemp -d)"
trap 'rm -rf "$WORKDIR"' EXIT

ln -s "$FIFO_DIR/fifo_pass.vec" "$WORKDIR/fifo_pass.vec"
cd "$WORKDIR"

echo "[1/4] Analyzing VHDL-2008 sources..."
ghdl -a --std=08 --workdir="$WORKDIR" "$SCRIPT_DIR/elastic_fifo.vhd"
ghdl -a --std=08 --workdir="$WORKDIR" "$SCRIPT_DIR/tb_elastic_fifo.vhd"

echo "[2/4] Elaborating testbench..."
ghdl -e --std=08 --workdir="$WORKDIR" tb_elastic_fifo

echo "[3/4] Running self-checking simulation..."
ghdl -r --std=08 --workdir="$WORKDIR" tb_elastic_fifo

echo "[4/4] Running GHDL synthesis check..."
ghdl --synth --std=08 --workdir="$WORKDIR" fifo_ctrl > "$WORKDIR/fifo_ctrl_synth.vhd"
ghdl --synth --std=08 --workdir="$WORKDIR" elastic_fifo_1entry > "$WORKDIR/elastic_fifo_1entry_synth.vhd"

echo "GHDL analyze, simulate, and synthesis succeeded (no files written to source)."

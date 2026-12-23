#!/usr/bin/env bash
# Compare the FIFO's public ports before and after ECP5 technology mapping.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p ../../../target
out=$(mktemp -d ../../../target/fifo-ecp5.XXXXXX)
echo "Build directory $out"
cp ../rtl/elastic_fifo.v ../ice40/ports_tb.v "$out/"
cd "$out"

if command -v yosys-config >/dev/null 2>&1; then
  models="$(yosys-config --datdir)/ecp5"
else
  models="$(dirname "$(command -v yosys)")/../share/yosys/ecp5"
fi

simulate() {
  local stage=$1
  shift
  iverilog -g2012 -s ports_tb -o "$stage.vvp" "$@" ports_tb.v
  vvp "$stage.vvp" "+TRACE_FILE=$stage.trace" | tee "$stage.log"
  grep -q '^PASS:' "$stage.log"
  test -s "$stage.trace"
}

simulate pre_synth elastic_fifo.v
yosys -ql synth.log -p 'read_verilog elastic_fifo.v; synth_ecp5 -top elastic_fifo_1entry; write_verilog -noattr mapped.v'
simulate post_synth mapped.v -I "$models" "$models/cells_sim.v"
diff -u pre_synth.trace post_synth.trace

#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p ../../../target
out=$(mktemp -d ../../../target/fifo-ice40.XXXXXX)
echo "Build directory $out"
cp ../rtl/elastic_fifo.v ports_tb.v selftest.v selftest_tb.v selftest.pcf "$out/"
cd "$out"

if command -v yosys-config >/dev/null 2>&1; then
  yosys_datdir="$(yosys-config --datdir)"
else
  yosys_datdir="$(dirname "$(command -v yosys)")/../share/yosys"
fi
cells_sim="$yosys_datdir/ice40/cells_sim.v"
if [ ! -f "$cells_sim" ]; then
  echo "ERROR: iCE40 cells_sim.v not found at $cells_sim" >&2
  exit 1
fi

iverilog -g2012 -s ports_tb -o ports_pre.vvp elastic_fifo.v ports_tb.v
vvp ports_pre.vvp +TRACE_FILE=pre_synth.trace | tee ports_pre.log
grep -q "^PASS:" ports_pre.log

iverilog -g2012 -s selftest_tb -o test.vvp elastic_fifo.v selftest.v selftest_tb.v
vvp test.vvp

yosys -ql synth_ports.log -p 'read_verilog elastic_fifo.v; synth_ice40 -top elastic_fifo_1entry; write_verilog -noattr synth_elastic_fifo.v; stat'
iverilog -g2012 -s ports_tb -o ports_post.vvp synth_elastic_fifo.v "$cells_sim" ports_tb.v
vvp ports_post.vvp +TRACE_FILE=post_synth.trace | tee ports_post.log
grep -q "^PASS:" ports_post.log
test -s pre_synth.trace
diff -u pre_synth.trace post_synth.trace

yosys -ql synth.log -p 'read_verilog elastic_fifo.v selftest.v; synth_ice40 -top selftest -json selftest.json; stat'
nextpnr-ice40 --hx1k --package tq144 --json selftest.json --pcf selftest.pcf --asc selftest.asc \
  --freq "${1:-12}" --seed 1 --report timing.json --detailed-timing-report 2>&1 | tee route.log
icepack selftest.asc selftest.bin
test -s selftest.bin

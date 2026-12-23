#!/usr/bin/env bash
# Exercise the same compiler and testbench jobs used by the Build view.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
app=${1:-"$root/target/release/logisim-evolution-rs"}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

reject() {
    local code=$1 expected=$2 rc=0
    shift 2
    "$app" "$@" >"$work/out" 2>"$work/err" || rc=$?
    if [[ $rc != "$code" ]] || ! grep -Fiq -- "$expected" "$work/err"; then
        echo "Expected exit $code with '$expected' from $*, got $rc" >&2
        cat "$work/out" "$work/err" >&2
        exit 1
    fi
}

rtl="$root/examples/fifo/rtl/elastic_fifo.v"
bench="$root/examples/fifo/ice40/ports_tb.v"
"$app" --lint-verilog --top elastic_fifo_1entry "$rtl"
"$app" --simulate-verilog --top ports_tb "$rtl" "$bench" | tee "$work/report"
grep -Fq 'PASS: 87 cycles verified, 0 errors' "$work/report"

printf '%s\n' 'module bad; assign ; endmodule' > "$work/syntax.v"
printf '%s\n' 'module tb; initial $fatal(1,"intentional failure"); endmodule' > "$work/fatal test.v"
"$app" --lint-verilog --top tb "$work/fatal test.v"
reject 255 'intentional failure' --simulate-verilog --top tb "$work/fatal test.v"
printf '%s\n' 'module tb; initial begin $stop; $display("unreachable"); end endmodule' > "$work/stop.v"
reject 255 'simulation failed' --simulate-verilog --top tb "$work/stop.v"
if grep -Fq 'unreachable' "$work/out" "$work/err"; then
    echo 'Simulation continued after $stop' >&2
    exit 1
fi
reject 255 'syntax.v:1' --lint-verilog --top bad "$work/syntax.v"
reject 255 absent_module --lint-verilog --top absent_module "$rtl"
reject 255 missing.v --simulate-verilog --top tb "$work/missing.v"
reject 2 --top --simulate-verilog "$bench"
reject 2 FILES --lint-verilog --top tb
reject 2 --lint-verilog --lint-verilog --simulate-verilog --top tb "$bench"
reject 2 --build-fpga --build-fpga icestick-hx1k tb "$work/build" --lint-verilog --top tb "$bench"
test ! -e "$work/build"
echo 'PASS: Verilog CLI lint, simulation and failure handling'

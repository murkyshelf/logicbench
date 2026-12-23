#!/usr/bin/env bash
# Compare the schematic FIFO with the reference RTL and build the exported FIFO on each board.
set -euo pipefail
if [[ $# -gt 2 || ( $# -eq 2 && $2 != --ecp5 ) ]]; then
    echo "Usage: $0 [cli-executable [--ecp5]]" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
app=${1:-"$root/target/release/logisim-evolution-rs"}
fifo="$root/examples/fifo"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# BASYS3 selects the legacy HDL exporter for the independent comparison.
"$app" --test-fpga elastic_fifo_1entry BASYS3 "$work/export" --hdl-language verilog "$fifo/elastic_fifo.circ"
sources=("$work/export/circuit/"*.v)
cat "${sources[@]}" > "$work/generated.v"

source "$root/tests/fifo-hdl-equivalence.sh"

simulate_ports reference "$fifo/rtl/elastic_fifo.v"
simulate_ports generated "${sources[@]}"
diff -u "$work/reference.trace" "$work/generated.trace"

iverilog -g2012 -s selftest_tb -o "$work/selftest.vvp" "${sources[@]}" \
    "$fifo/ice40/selftest.v" "$fifo/ice40/selftest_tb.v"
vvp "$work/selftest.vvp" | tee "$work/selftest.log"
grep -q '^PASS: clean traffic and injected fault' "$work/selftest.log"

if command -v yosys-config >/dev/null 2>&1; then
    datdir=$(yosys-config --datdir)
else
    datdir="$(dirname "$(command -v yosys)")/../share/yosys"
fi

verify_board() {
    local family=$1 board=$2 ext=$3
    local models="$datdir/$family"
    echo "Checking $board"
    # Synthesize the FIFO alone for public-port comparison. The board wrapper exposes only LEDs.
    (cd "$work" && yosys -ql "$family.log" -p \
        "read_verilog generated.v; synth_$family -top elastic_fifo_1entry; write_verilog -noattr $family.v")
    simulate_ports "$family" "$work/$family.v" -I "$models" "$models/cells_sim.v"
    diff -u "$work/reference.trace" "$work/$family.trace"
    "$app" --build-fpga "$board" selftest "$work/$board" "${sources[@]}" "$fifo/ice40/selftest.v"
    test -s "$work/$board/bitstream.$ext"
    test -s "$work/$board/timing.json"

    # Generate directly from the schematic without the manual export or reference RTL.
    "$app" --build-fpga "$board" selftest "$work/direct-$board" \
        --toplevel-circuit elastic_fifo_1entry "$fifo/elastic_fifo.circ" "$fifo/ice40/selftest.v"
    test -s "$work/direct-$board/bitstream.$ext"
    test -s "$work/direct-$board/timing.json"
}

if "$app" --build-fpga icestick-hx1k selftest "$work/ambiguous" \
    "$fifo/ice40/selftest.v" "$fifo/elastic_fifo.circ" >"$work/ambiguous.log" 2>&1; then
    echo "Expected a misplaced schematic input to fail" >&2
    exit 1
fi
grep -q 'as the first input' "$work/ambiguous.log"
test ! -e "$work/ambiguous"

verify_board ice40 icestick-hx1k bin
if [[ ${2:-} == --ecp5 ]]; then
    verify_board ecp5 ulx3s-85f bit
fi
echo 'PASS: schematic FIFO matches reference and mapped traces, board builds complete'

#!/usr/bin/env bash
# Public-port comparison shared with fifo-board-equivalence.sh.
simulate_ports() {
    local name=$1
    shift
    iverilog -g2012 -s ports_tb -o "$work/$name.vvp" "$@" "$fifo/ice40/ports_tb.v"
    vvp "$work/$name.vvp" "+TRACE_FILE=$work/$name.trace" | tee "$work/$name.log"
    grep -q '^PASS: 87 cycles verified, 0 errors' "$work/$name.log"
    test "$(wc -l < "$work/$name.trace")" -eq 87
}

if [[ ${BASH_SOURCE[0]} != "$0" ]]; then
    return
fi

set -euo pipefail
if [[ $# -gt 2 || ( $# -eq 2 && $2 != --vhdl ) ]]; then
    echo "Usage: $0 [cli-executable [--vhdl]]" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
app=${1:-"$root/target/release/logisim-evolution-rs"}
fifo="$root/examples/fifo"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The root includes the labeled Clock and the same public ports as its FIFO instance.
if [[ ${2:-} == --vhdl ]]; then
    "$app" --test-fpga main BASYS3 "$work/vhdl" --hdl-language vhdl "$fifo/elastic_fifo.circ"
fi
"$app" --test-fpga main BASYS3 "$work/verilog" --hdl-language verilog "$fifo/elastic_fifo.circ"
cd "$work"
# Convert only the strict FIFO fixture format. Start each independent set with reset.
python3 - "$fifo" <<'PY'
from pathlib import Path
import sys

for name, count in [("pass", 13), ("fail", 6)]:
    lines = (Path(sys.argv[1]) / f"fifo_{name}.vec").read_text().splitlines()
    lines = [l for l in map(str.strip, lines) if l and not l.startswith("#")]
    if len(lines) != count + 1 or lines[0].split() != (
        "<set> <seq> clk rst in_valid in_data[4] out_ready in_ready out_valid out_data[4]".split()
    ):
        raise SystemExit(f"Unexpected header or length for fifo_{name}.vec")
    with open(f"{name}.dat", "w") as stream:
        for row, line in enumerate(lines[1:], 1):
            group, seq, clk, rst, valid, data, ready, ir, ov, od = line.split()
            bits = (clk, rst, valid, ready, ir, ov)
            value = int(data, 0)
            expected = -1 if od == "<DC>" else int(od, 0)
            if (any(b not in ("0", "1") for b in bits) or not 0 <= value < 16
                    or (od != "<DC>" and not 0 <= expected < 16)):
                raise SystemExit(f"Invalid values in fifo_{name}.vec row {row}")
            print(int(int(seq) == 1), clk, rst, valid, value, ready, ir, ov, expected, file=stream)
PY
cat > shell_tb.v <<'VERILOG'
module shell_tb;
    reg clk, rst, in_valid, out_ready;
    reg [3:0] in_data;
    wire in_ready, out_valid;
    wire [3:0] out_data;
    integer fd, first, next_rst, next_clk, want_ready, want_valid, want_data;
    integer row = 0, errors = 0;
    string path;
    logisimTopLevelShell dut(.*);
    initial begin
        if (!$value$plusargs("INPUT=%s",path)) $fatal(1, "missing input");
        fd = $fopen(path,"r");
        if (!fd) $fatal(1, "cannot open vectors");
        while ($fscanf(fd, "%d %d %d %d %d %d %d %d %d", first, next_clk, next_rst,
                       in_valid, in_data, out_ready, want_ready, want_valid, want_data) == 9) begin
            row = row + 1;
            if (first) begin
                clk = 0; rst = 1;
                #1;
            end
            rst = next_rst;
            #1 clk = next_clk;
            #1;
            if (in_ready !== want_ready[0] || out_valid !== want_valid[0] ||
                (want_data != -1 && out_data !== want_data[3:0])) begin
                $display("Mismatch row %0d: in_ready=%b out_valid=%b out_data=%b", row, in_ready, out_valid, out_data);
                errors = errors + 1;
            end
        end
        $fclose(fd);
        if (errors) $fatal(1, "%0d mismatches in %0d rows", errors, row);
        $display("PASS: %0d generated main shell vectors", row);
    end
endmodule
VERILOG
iverilog -g2012 -s shell_tb -o shell.vvp verilog/circuit/*.v verilog/toplevel/logisimTopLevelShell.v shell_tb.v
vvp shell.vvp +INPUT=pass.dat | tee shell.log
grep -qx 'PASS: 13 generated main shell vectors' shell.log
if vvp shell.vvp +INPUT=fail.dat > negative.log; then
    echo 'Expected mismatches on rows 4 and 6' >&2
    exit 1
fi
grep -q 'Mismatch row 4: in_ready=0' negative.log
grep -q 'Mismatch row 6: .*out_data=1010' negative.log
grep -q '2 mismatches in 6 rows' negative.log

simulate_ports reference "$fifo/rtl/elastic_fifo.v"
simulate_ports generated verilog/circuit/*.v
diff -u reference.trace generated.trace
yosys -ql synth.log -p 'read_verilog verilog/circuit/*.v; synth -top elastic_fifo_1entry; write_verilog -noattr mapped.v'
simulate_ports mapped mapped.v
diff -u reference.trace mapped.trace

check_faulty_ports() {
    local name=$1
    shift
    iverilog -g2012 -s ports_tb -o "$work/$name.vvp" "$@" "$fifo/ice40/ports_tb.v"
    if vvp "$work/$name.vvp" > "$work/$name.log" 2>&1; then
        echo "Expected runtime mismatch for $name" >&2
        exit 1
    fi
    grep -Fq 'FAIL cycle=0 rst=1 in_v=0 in_d=0 out_r=0 | got(in_r=0 out_v=0 out_d=0) exp(in_r=1 out_v=0 out_d=0)' "$work/$name.log"
    grep -Fq 'FAIL: 87 errors in 87 cycles' "$work/$name.log"
}
cp -r verilog/circuit faulty
python3 - <<'PY'
from pathlib import Path
import re
p = Path("faulty/fifo_ctrl.v")
text, n = re.subn(r'^(\s*assign\s+in_ready\s*=\s*)([^;]+)(;)', r'\g<1>~(\2)\3', p.read_text(), count=1, flags=re.M)
if n != 1:
    raise SystemExit("Expected one in_ready assignment in faulty/fifo_ctrl.v")
p.write_text(text)
PY
check_faulty_ports faulty_rtl faulty/*.v
yosys -ql faulty_synth.log -p 'read_verilog faulty/*.v; synth -top elastic_fifo_1entry; write_verilog -noattr faulty_mapped.v'
check_faulty_ports faulty_mapped faulty_mapped.v
echo 'PASS: generated FIFO Verilog, generic synthesis and root shell vectors'

if [[ ${2:-} != --vhdl ]]; then exit 0; fi
ghdl -a --std=08 vhdl/circuit/fifo_ctrl.vhd vhdl/circuit/elastic_fifo_1entry.vhd \
    vhdl/circuit/main.vhd vhdl/toplevel/logisimTopLevelShell.vhd "$fifo/vhdl/tb_elastic_fifo.vhd"
ghdl -e --std=08 logisimTopLevelShell
ghdl -e --std=08 tb_elastic_fifo
ghdl -r --std=08 tb_elastic_fifo -gVEC_FILE="$fifo/fifo_pass.vec" --assert-level=error | tee vhdl.log
grep -Fq 'PASS: 13 vec rows + 80 stress cycles verified, 0 errors' vhdl.log

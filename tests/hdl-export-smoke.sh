#!/usr/bin/env bash
set -euo pipefail
if [[ $# -gt 2 || ( $# -eq 2 && $2 != --vhdl ) ]]; then
    echo "Usage: $0 [cli-executable [--vhdl]]" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
app=$(realpath "${1:-target/debug/logisim-evolution-rs}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Both splitter branches carry x[1]. Check the exported wrapper and the circuit together.
fixture=../logisim-evolution/src/test/resources/fpga/splitter-same-source.circ
if [[ ${2:-} == --vhdl ]]; then
    "$app" --test-fpga main BASYS3 "$work/export" --hdl-language vhdl "$fixture"
fi
"$app" --test-fpga main BASYS3 "$work/verilog" --hdl-language verilog "$fixture"
if "$app" --test-fpga main BASYS3 "$work/invalid" --hdl-language invalid "$fixture" 2>"$work/error"; then
    echo "Unexpectedly accepted invalid HDL language" >&2
    exit 1
fi
test ! -e "$work/invalid"
cd "$work"
cat > tb.v <<'VERILOG'
module tb;
    reg [1:0] x;
    wire y;
    integer i;
    logisimTopLevelShell dut(.x(x), .y(y));
    initial begin
        for (i = 0; i < 4; i = i + 1) begin
            x = i;
            #1;
            if (y !== x[1])
                $fatal(1, "x=%b expected %b got %b", x, x[1], y);
        end
        $display("PASS: generated splitter shell matched x[1] on all four inputs");
    end
endmodule
VERILOG
iverilog -g2012 -s tb -o tb.vvp verilog/circuit/main.v verilog/toplevel/logisimTopLevelShell.v tb.v
vvp tb.vvp

if [[ ${2:-} != --vhdl ]]; then exit 0; fi
cat > tb.vhd <<'VHDL'
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity tb is end entity;
architecture test of tb is
    signal x : std_logic_vector(1 downto 0);
    signal y : std_logic;
begin
    dut : entity work.logisimTopLevelShell port map (x => x, y => y);
    process
    begin
        for i in 0 to 3 loop
            x <= std_logic_vector(to_unsigned(i, x'length));
            wait for 1 ns;
            assert y = x(1)
                report "x=" & to_string(x) & " expected " & std_logic'image(x(1)) &
                       " got " & std_logic'image(y) severity failure;
        end loop;
        report "PASS: generated splitter shell matched x(1) on all four inputs";
        wait;
    end process;
end architecture;
VHDL
ghdl -a --std=08 export/circuit/main.vhd export/toplevel/logisimTopLevelShell.vhd tb.vhd
ghdl -e --std=08 tb
ghdl -r --std=08 tb --assert-level=error

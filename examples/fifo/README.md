# One-Entry Elastic FIFO Example

A hierarchical 4-bit, 1-entry valid/ready elastic FIFO (skid buffer) for `logisim-evolution-rs`.

## Hierarchy

- `main`: Top-level test harness with `clk`, `rst`, `in_valid`, `in_data[4]`, `out_ready`, `in_ready`, `out_valid`, and `out_data[4]`.
- `elastic_fifo_1entry`: Combines the control FSM subcircuit with a 4-bit rising-edge `Register` (`data_reg`).
- `fifo_ctrl`: Control logic and 1-bit `D Flip-Flop` (`full_ff`) implementing:
  - `out_valid = full`
  - `in_ready = ~full | out_ready`
  - `wr_en = in_valid & in_ready`
  - `next_full = wr_en | (full & ~out_ready)`

## Test Vectors

- `fifo_pass.vec`: Sequential test covering reset, push (`0xA`), backpressure hold, simultaneous pop+push (`0x5`), drain to empty, and reset-while-full.
- `fifo_fail.vec`: Deliberately failing vector asserting incorrect `in_ready` (row 4) and `out_data` (row 6) under backpressure.

## Lint and simulate trusted Verilog

Install Icarus Verilog (`iverilog` and `vvp`) and run from the repository root. Use trusted HDL only. The tools run in a temporary directory with your account's permissions.

```bash
app=target/debug/logisim-evolution-rs
"$app" --lint-verilog --top elastic_fifo_1entry examples/fifo/rtl/elastic_fifo.v
"$app" --simulate-verilog --top ports_tb examples/fifo/rtl/elastic_fifo.v examples/fifo/ice40/ports_tb.v
```

Lint checks the design without running a testbench. For simulation, select the testbench as the top module and check for `PASS: 87 cycles verified, 0 errors`. A successful process exit alone does not prove functional correctness.

## Verify generated Verilog

Run these checks from the repository root with the sibling Java repository available for the BASYS3 board and splitter fixtures. The default checks use Python 3, Icarus Verilog and Yosys.

```bash
bash tests/hdl-export-smoke.sh target/debug/logisim-evolution-rs
bash tests/fifo-hdl-equivalence.sh target/debug/logisim-evolution-rs
```

The first check tests all four splitter inputs. The second runs the generated `main` wrapper against all 13 passing rows and requires exactly the expected failures at rows 4 and 6 of `fifo_fail.vec`. It also compares 87 cycles of public-port behavior across the reference RTL, generated FIFO and generic Yosys netlist.

For optional VHDL coverage, install GHDL and append `--vhdl` after the executable path in either command. The default checks run without GHDL.

## FPGA Build Guide (`selftest`)

[examples/fifo/rtl/elastic_fifo.v](rtl/elastic_fifo.v) implements `elastic_fifo_1entry` and [examples/fifo/ice40/selftest.v](ice40/selftest.v) wraps it in the `selftest` top module.

### Supported Ports

Top modules targeted by `--build-fpga` and the GPUI `Build` workspace must use only 1-bit scalar board ports:

- Required input: `clki`
- Outputs (at least one required): `led1`, `led2`, `led3`, `led4`, `led5`

Any non-scalar or unrecognized port, or missing `clki` / `led1`..`led5`, fails post-synthesis constraint generation.

### CLI (`--build-fpga`)

Requires `yosys`, `nextpnr-ice40` + `icepack` (for `icestick-hx1k`, 12 MHz default), or `nextpnr-ecp5` + `ecppack` (for `ulx3s-85f`, 25 MHz default) on `PATH`, and a non-existent `FRESH_DIRECTORY`:

```bash
# Lattice iCEstick (12 MHz default -> bitstream.bin)
cargo run -p logisim-app -- --build-fpga icestick-hx1k selftest FRESH_DIRECTORY \
  examples/fifo/rtl/elastic_fifo.v examples/fifo/ice40/selftest.v

# Radiona ULX3S-85F (25 MHz default -> bitstream.bit)
cargo run -p logisim-app -- --build-fpga ulx3s-85f selftest FRESH_DIRECTORY_ULX3S \
  examples/fifo/rtl/elastic_fifo.v examples/fifo/ice40/selftest.v
```

### Build directly from the schematic

From the repository root, pass one `.circ` or `.lsebdl` as the first source. Any remaining files provide Verilog wrappers. The CLI generates the selected circuit and its dependencies, so omit the handwritten FIFO RTL.

```bash
cargo run -p logisim-app -- --build-fpga icestick-hx1k selftest FRESH_DIRECTORY_SCHEMATIC \
  --toplevel-circuit elastic_fifo_1entry \
  examples/fifo/elastic_fifo.circ examples/fifo/ice40/selftest.v
```

Here `elastic_fifo_1entry` selects the schematic and `selftest` selects the Verilog wrapper that drives the board LEDs. Without `--toplevel-circuit`, the circuit name defaults to the synthesis top. A wrapper is optional if the circuit already exposes the board's scalar ports. For ULX3S, use `ulx3s-85f` and a new output directory. These commands build bitstreams only.

### Replay a Build Snapshot (`--replay-fpga RUN_JSON FRESH_DIR`)

To rebuild and verify a snapshot from a successful new FPGA run (such as the direct schematic flow above) into a non-existent `FRESH_DIR`:

```bash
cargo run -p logisim-app -- --replay-fpga FRESH_DIRECTORY_SCHEMATIC/run.json FRESH_DIR
```

Use only trusted `run.json` manifests and snapshot directories. Replay applies only to successful new runs, uses the snapshot's copied Verilog and `board.json` board inputs, requires matching FPGA tools on `PATH`, and routes with seed `1`. It checks for an identical regenerated bitstream hash before publication and performs no board programming.

### GPUI `Build` Workspace

1. Open **Build** with **Alt+4**. Choose **Verilog files** or, with the FIFO schematic open on the `elastic_fifo_1entry` tab, **Schematic**.
2. Select **iCEstick 12 MHz**, **ULX3S 25 MHz** or **Custom profile…**. Review the logical ports, directions and package pins in the assignment table.
3. Choose **Build…**. If the profile changed, review the updated mapping and choose **Build…** again.
4. For **Verilog files**, enter `examples/fifo/rtl/elastic_fifo.v;examples/fifo/ice40/selftest.v`. For **Schematic**, enter only the wrapper `examples/fifo/ice40/selftest.v`.
5. Enter top module `selftest`, then a fresh output directory. The report replaces the table. Selecting another mapping marks the previous report stale.

### Failed 500 MHz Override (`--freq-mhz 500`)

Overriding the clock target above what the design/router meets (for example `--freq-mhz 500`) fails before packing:

```bash
cargo run -p logisim-app -- --build-fpga icestick-hx1k selftest FRESH_DIRECTORY_500 \
  --freq-mhz 500 examples/fifo/rtl/elastic_fifo.v examples/fifo/ice40/selftest.v
```

`nextpnr` targets `--freq 500` and the pre-pack validator checks `timing.json` (`achieved >= constraint`, `constraint >= 500`, `achieved >= 500`). On failure, `run.json` records `"status": "failed"`, populates `"error"`, sets `"bitstream": null`, and publishes no bitstream file.

### Generated Files

Inside `FRESH_DIRECTORY`:

- `0.v`, `1.v`, `synth.ys`, `design.json`: Copied Verilog inputs, Yosys script, and synthesized netlist.
- `constraints.pcf` (`icestick-hx1k`) or `constraints.lpf` (`ulx3s-85f`): Generated pin constraints for `clki` and `led1`..`led5`.
- `routed.config`, `timing.json`: Place-and-route output and `nextpnr` timing/utilization report (`fmax`, `utilization`, `critical_paths`).
- `synth.stdout.log`, `synth.stderr.log`, `route.stdout.log`, `route.stderr.log`, and (on pass) `pack.stdout.log`, `pack.stderr.log`: Stage logs.
- `run.json`: Build metadata (`board`, `top`, `frequency_mhz`, `sources`, `status`, `error`, `bitstream`, `timing`, `stages`).
- `bitstream.bin` (`icestick-hx1k`) or `bitstream.bit` (`ulx3s-85f`): Published only after `timing.json` validation and packing succeed.

> Note: This guide covers HDL synthesis, place-and-route, static timing validation, and bitstream generation only; no physical board programming or hardware testing is claimed.

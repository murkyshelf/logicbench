# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Users

- VLSI, RTL and FPGA engineers designing digital circuits, verifying timing and behavior, generating Verilog and building iCE40 and ECP5 bitstreams. VHDL support remains experimental for 1.0.
- Computer architecture and SoC educators/students building and stepping RISC-V (`RV32IM`), Nios II, and classic TTL/MSI circuits with familiar Logisim-evolution workflows.

## Product Purpose

Logisim-evolution v5.2.0-dev (Rust) is a native Linux desktop EDA schematic capture and 4-value (`0`/`1`/`X`/`E`) digital logic simulator built on a Rust simulation core (`logisim-*` workspace crates) and a GPUI desktop UI modeled on upstream Java Logisim-evolution (`FlatIntelliJLaf` / `FlatDarkLaf`) with upgraded vector craft and native responsiveness.

## Positioning

Combines upstream Java Logisim-evolution layout familiarity and full simulation parity (85 TTL chips across 14 component libraries, subcircuits, Keep-Connected Move, Yosys Verilog/BLIF, `.circ`/`.lsebdl` round-trips, SoC CPUs, and FPGA HDL generation) with instant native Rust startup and crisp HiDPI vector rendering.

## Operating Context

- **Desktop editor**. The project tree and component search sit beside the schematic. Properties and signals use a separate pane on wide windows and share the project sidebar on compact windows. Dark mode is the default. Simulation controls, zoom, and the circuit picker are in the header. The status bar shows tool instructions and cursor coordinates.
- **Direct Schematic Drafting**: 10px Logisim dot grid, `Poke`, `Edit` (with pin-drag wiring), `Wiring`, and `Text` modes, `R` rotation, wheel zoom, middle/right-drag pan, and live Logisim 4-state wire colors (`#00D200` / `#006400` / `#2828FF` / `#C00000` light; `#2CE66B` / `#2E8B47` / `#4D9EFF` / `#F45B5B` dark).

## Capabilities and Constraints

- Rust and GPUI desktop architecture.
- Preserve all 14 component libraries, CLI (`logisim-cli`), file parsers (`.circ`, `.lsebdl`, Yosys JSON, BLIF, Basys3 XML), and all workspace tests.
- Never modify the Java reference repository `../logisim-evolution/`.

## Brand Commitments

- **Native GPUI interface**. The editor uses a slate palette, a low-contrast grid, and distinct semantic colors for simulated signals.
- **No Unsolicited Extra Clutter**: Clean schematic viewport dominates without heavy KiCad borders, coordinate rulers, side toolstrips, or unrequested permanent drawers.

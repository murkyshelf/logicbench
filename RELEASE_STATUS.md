# 1.0 acceptance record

This is a development build. A passing fixture covers its inputs only. The numbered gates in [the release plan](RELEASE_PLAN.md) remain the release criteria.

## Reproduce

Use Rust 1.96.1, the locked dependencies, Yosys 0.33, Icarus Verilog 12.0 and ngspice 42. Verilog is required for 1.0. VHDL remains experimental. Check out Logisim-evolution revision `a6018152e79fe772a798b49df28d8c4f1eb416ea` in the sibling directory `../logisim-evolution` for upstream fixture tests. Linux linking requires the xkbcommon X11 development library.

```sh
cargo test --workspace --locked --no-fail-fast
cargo build --release --locked -p logisim-app
tests/release-smoke.sh target/release/logisim-evolution-rs
(cd ../logisim-evolution && ./gradlew shadowJar)
tests/java-roundtrip.sh target/release/logisim-evolution-rs
bash examples/fifo/rtl/verify_synth.sh
bash examples/fifo/ice40/build.sh 12
bash examples/fifo/ecp5/verify_synth.sh
bash tests/verilog-run.sh target/release/logisim-evolution-rs
bash tests/hdl-export-smoke.sh target/release/logisim-evolution-rs
bash tests/fifo-hdl-equivalence.sh target/release/logisim-evolution-rs
bash tests/fifo-board-equivalence.sh target/release/logisim-evolution-rs --ecp5
bash tests/fpga-smoke.sh target/release/logisim-evolution-rs --ecp5
bash tests/fpga-replay.sh target/release/logisim-evolution-rs --ecp5
target/release/logisim-evolution-rs --check-fpga-tools icestick-hx1k
fpga_run=$(mktemp -d)/run
target/release/logisim-evolution-rs --build-fpga boards/icestick-hx1k.json selftest "$fpga_run" examples/fifo/rtl/elastic_fifo.v examples/fifo/ice40/selftest.v
target/release/logisim-evolution-rs --replay-fpga "$fpga_run/run.json" "$(mktemp -d)/replay"
cargo test --release --locked -p logisim-gui --test performance -- --ignored --nocapture
```

| Workflow | Reproducible evidence | Remaining checks |
|---|---|---|
| Hierarchy and recovery | 122 workspace tests passed (one release benchmark excluded from this run), including GUI tests `clipboard_recovery_and_replay_preserve_fifo` and `repeated_connected_group_moves_undo_redo_save_and_reopen` and file atomic-write/backup tests. Release `tests/java-roundtrip.sh` passed 13/13 rows in both engines and detected errors at rows 4 and 6. | Additional Java fixtures, custom symbol editing, unsaved new documents and concurrent recovery |
| Digital verification | Open examples/fifo/elastic_fifo.circ. Alt+2 opens Verify. Run fifo_fail.vec, select row 6 and inspect out_data = 1010. Run fifo_pass.vec for 13/13. Export run to a new directory and run the argument array in run.json there. | Broader assertion and regression suite coverage |
| Analog | logisim-spice/tests/release_reference.rs checks OP divider, RC transient, low-pass AC and DC sweep. The transient limit is 50 mV. The nested divider sweep matched all four supply/load labels and voltages within 10 µV. spice_tests.rs covers ASC, RAW, nested steps, device parasitics, behavioral IF and VDMOS. logisim-std tests exercise DAC to ADC. X11 checks covered a transient plot, inspection, killing a sweep worker and retaining the previous result. | Broader model and directive compatibility, multi-run overlays and PVT coverage |
| Verilog | The reference RTL passed 80 cycles before and after generic synthesis. The generated hierarchical FIFO with a D flip-flop and 4-bit register matched the reference on 87 public-port cycles before and after synthesis. Inverting `in_ready` in the exported controller produced 87 mismatches in 87 cycles before and after generic synthesis. Recursive instances and an invalid register trigger were rejected. Icarus verified all four BASYS3 splitter inputs. | Sequential equivalence covers defined binary inputs only. Driven preset and `high`/`low` triggers export to HDL and match the simulator (`cargo test -p logisim-cli --test sequential_export -- --ignored`, needs Icarus Verilog and GHDL). iCE40 and ECP5 cannot map clear and preset together, ECP5 cannot map preset alone, and nextpnr rejects the latch loops from level triggers. BASYS3 routing and hardware remain untested. |
| Verilog tools | Debug, release and installed CLI lint and simulation checks passed. The release rejected syntax errors, missing inputs, `$fatal` and `$stop`. Build on X11 (Xvfb/Xfwm4) and native Wayland (nested GNOME) showed successful lint, a file and line for invalid RTL, 87 passing FIFO cycles, cancellation of a looping testbench and clean Alt+F4 exit. | Repeat GUI checks on the installed package. |
| FPGA logic | Both iCE40 and ECP5 mapped FIFO cores matched 87 reference cycles. The wrapper detected an injected fault. Both boards produced bitstreams from exported Verilog and directly from the schematic plus wrapper. | Routed wrapper simulation and physical testing remain open. Phase 5F requires an iCEstick. |
| Release CLI | Release smoke, Java round-trip, HDL export, both FPGA targets and the JSON iCEstick build passed. FPGA checks rejected a 500 MHz target without publishing a bitstream, missing top, unknown board, invalid port `led99` and reused directory. | The extracted candidate passed all seven FPGA checks. Repeat with standard tool installations. |
| FPGA replay | The release CLI and the installed package reproduced byte-identical iCEstick and ULX3S bitstreams from relocated snapshots. Invalid inputs, paths, tool versions and hashes failed. Injected manifest commands never ran. | Repeat with independent tool installations. |
| Timing failure | At 500 MHz, both reference RTL and schematic FIFO builds for iCEstick exited 255 after routing. CLI output and `run.json` both reported 194.33 MHz and a 5.145 ns path from `$nextpnr_ICESTORM_LC_1.CLK` to `led1_SB_LUT4_I2_LC.I3`. Neither build packed a bitstream. | These are routing estimates. Hardware measurements remain open. |
| Build view | Debug GPUI under Xvfb and Xfwm4 produced timing estimates of 194.33 MHz for iCEstick and 259.67 MHz for ULX3S. Pin review, changed-profile detection, cancellation and custom profile comparison passed. Clicking `1.v:18` highlighted `cycles <= cycles + 1;` in the saved Verilog snapshot. | Verify packaged GUI on both display backends. |
| Window close | After fixing an X11 panic, debug Alt+F4 on Xvfb with Xfwm4 and native Wayland under nested GNOME exited 0 for a clean document. Cancel preserved an unsaved AND gate and Discard exited 0 on both. | Repeat the packaged desktop matrix including Save and Close. |
| Linux packaging | Two archives of the same release binary were byte-identical. Checksum, layout, CLI, desktop files, temporary install/uninstall and installed FPGA smoke checks passed. | The updated archive includes FIFO sources, test vectors and board profiles. Installed files passed 87 simulation cycles and produced an iCEstick bitstream from the bundled schematic. The new archive passed install, uninstall and seven FPGA checks. Independent clean builds, upgrade, AT-SPI, documentation and licensing remain open. |

In Design, select an indented instance to enter its schematic. Click a parent in the breadcrumb path to return to its previous view. With a completed vector run, select a wire or pin inside an instance and use Probe net in Analyze. The engine reruns the vectors and samples that instance. A changed design invalidates probes on rerun. Mark A and select another sample for the row delta. These are recorded values. The canvas displays the live simulation.

In Build (`Alt+4`), choose **Lint .v** or **Run testbench**. Enter source paths separated by semicolons, then the top module. For the FIFO simulation use `examples/fifo/rtl/elastic_fifo.v;examples/fifo/ice40/ports_tb.v` and `ports_tb`. The CLI equivalents are `--lint-verilog --top MODULE FILE...` and `--simulate-verilog --top TESTBENCH FILE...`. Run only trusted HDL. Icarus jobs have a 60-second timeout and a 4 MiB log limit. Check the testbench verdict in addition to process exit status.

For a direct CLI build, pass one `.circ` or `.lsebdl` first, followed by optional Verilog wrappers. The schematic name defaults to the synthesis top. The [FIFO example](examples/fifo/README.md) selects `--toplevel-circuit elastic_fifo_1entry` and uses `selftest` as the board top.

In Build, choose Synthesize .v, enter the single-file path examples/fifo/rtl/elastic_fifo.v and use elastic_fifo_1entry as the top module. This checks generic Yosys synthesis only.

For a GPUI board build (`Alt+4`), select `icestick-hx1k`, `ulx3s-85f` or a custom board profile `.json` path. Review the assignments, choose **Build…** and enter `examples/fifo/rtl/elastic_fifo.v;examples/fifo/ice40/selftest.v` (semicolon-separated paths), top `selftest` and a fresh output directory. CLI `--check-fpga-tools <BOARD>` inspects `yosys`, router and packer availability on `PATH` without building.

Use `--replay-fpga RUN_JSON FRESH_DIR` with a trusted version 1 snapshot and matching tools. Choose a new directory outside the snapshot. Replay checks input and output hashes, ignores recorded commands and never programs hardware. Hashes detect changes but cannot establish who created a snapshot. HDL tools run without a sandbox.

To flash a successful build, run `--program-fpga RUN_JSON`. It checks the profile and bitstream hashes and prints what would be written. Add `--confirm SHA256` with the printed hash to run `iceprog` (iCEstick) or `openFPGALoader -b ulx3s` (ULX3S, volatile SRAM load). Programming has not been tested on hardware.

Bundled profiles target iCEstick HX1K (12 MHz, PCF, `.bin`) and ULX3S 85F (25 MHz, LPF, `.bit`). BASYS3 supports DRC and HDL export only. To customize a version 1 JSON profile, copy a bundled file, rename logical ports using valid Verilog identifiers and omit unused LEDs. Keep one scalar clock input and at least one scalar LED output. Preserve the board ID and allowed pin/direction pairs. Duplicate pins or ports, unknown fields, unlisted ports and buses are rejected. Profiles cannot specify commands.

The ECP5 runs used locally extracted Ubuntu nextpnr-ecp5 0.6-3build5 and Trellis 1.4-2build4 packages with a wrapper and relocated binary redirecting nextpnr's compiled-in chip database path to the local copy.

In Simulate → Analog / SPICE, choose a backend, run a circuit or deck, then Inspect a trace. Mark A captures a sample. Move B with the sample or pan controls. Export to a new CSV or RAW file. CSV uses the primary plot. Cancel terminates the child solver. Run only trusted decks and HDL sources. The child process is not a security sandbox.

Alt+1 returns to Design. Alt+3 opens Analyze, Alt+4 opens Build. Clipboard selections stay within one project. Saved .circ documents use a sibling autosave file. Choose File → Recover Autosave on the original clean document to review recovered edits before saving. Numbered backups stop at 20 to avoid overwriting existing files.

## Optional VHDL checks

With GHDL 4.1.0, the reference and generated FIFO simulations passed 13 vector rows and 80 stress cycles. Both reference modules synthesized, and the generated splitter wrapper passed all four inputs. Run `bash examples/fifo/vhdl/run_ghdl.sh` and append `--vhdl` after the executable path in the `hdl-export-smoke.sh` and `fifo-hdl-equivalence.sh` commands for this experimental coverage.

## Release performance

On playground (Ryzen 7 7435HS), the optimized offscreen benchmark passed. The first three measurements used one warmup and 20 samples.

| Operation | Measured | Budget |
|---|---:|---:|
| Open 10,000 gates | p95 589.75 ms | < 2,000 ms |
| Drag and construct paint scene | p95 16.39 ms | < 50 ms |
| Navigate 100,000 analog samples | p95 0.15 ms | < 50 ms |
| Run FIFO vectors 100 times | p95 6.57 ms | Informational |
| RSS growth from run 1 to 100 | 0.00 MiB | < 50 MiB |

GPUI event dispatch, waveform rendering, digital history, GPU rasterization and frame presentation remain unmeasured. The native drag-to-present gate is still open.

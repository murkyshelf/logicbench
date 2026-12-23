# 1.0 release plan · VLSI design and verification toolkit

See the [acceptance record](RELEASE_STATUS.md) for fixtures, versions, commands and open checks.

Build a dark-first Rust/GPUI desktop for VLSI engineers on Linux X11 and Wayland. An engineer should be able to take a block from schematic or RTL through simulation, isolate a failure, verify a fix and hand a teammate a reproducible run.

## Workbench design

Organize the interface around the active design and its runs. Logisim-evolution supplies compatibility fixtures only. Design the layout, icons, commands and navigation independently.

- **Design** keeps the schematic or HDL editor central. A compact hierarchy navigator shows instances and nets. Breadcrumbs retain instance context. Search places parts or runs commands. Selection opens a collapsible property inspector.
- **Verify** splits the editor with a testbench and results table. The run bar shows top module, test, corner, backend and status. Selecting a failure opens its instance, signal and timestamp.
- **Analyze** gives waveforms the main area. Selecting a net adds its trace. Selecting a trace highlights its source. Pin a baseline, overlay a rerun and measure cursor deltas.
- **Build** shows synthesis reports, constraints and tool logs beside source. Selecting a diagnostic navigates to the affected object or line.

Switch views without losing selection, zoom, probes or unsaved edits. Use compact vector icons, readable numeric columns, restrained color and explicit labels for failure and stale data. Preserve keyboard access, visible focus, light theme and narrow layouts.

## Delivery order and acceptance

| Phase | Deliverable | Pass when |
|---|---|---|
| 0 · Baseline | Track each supported workflow, fixture, expected output, tool version and verification status. Set performance budgets on a named test machine. Pin the sibling Java revision for digital behavior and list supported SPICE dialects, models and formats. | Every advertised capability has a repeatable check. Unsupported constructs produce explicit diagnostics. |
| 1 · Desktop foundation | Retain verified native window controls, editing, scaling and preferences. Apply the existing desktop checks to each new view. | Development build passed the checks below. Repeat on packaged builds. |
| 2 · Design and data safety | Implement the Design view, hierarchy, reusable symbols, snapped routing, junctions, buses, splitters, group transforms, clipboard and undo. Cover safe saves, backups, autosave and recovery. | Move a wired group repeatedly without stray segments. Undo, redo and reopen a hierarchical design with identical connectivity, attributes and symbols. Round-trip supported .circ fixtures in both apps. Simulate a failed write and crash, then recover. |
| 3 · Digital verification | Add Verify and Analyze for clocks, hierarchical probes, buses, four-state vectors, assertions, memory and regression suites. Cover width errors, oscillation, combinational analysis and supported SoC/Tcl examples. | Find a failing FIFO cycle from the results table, inspect its waveform, fix the design and rerun. Desktop and CLI report the same pass counts and failing cycles. |
| 4 · Analog and mixed signal | Validate device parameters, models and includes. Support operating point, transient, AC, DC and parameter or process/voltage/temperature sweeps. Add crossing checks, progress, cancel, measurements and CSV/RAW export. | Compare divider, RC, filter, sweep and mixed-signal results against declared tolerances. Import supported .asc, netlist and .raw fixtures. Compare two corners and export measured data. Cancellation preserves prior results. |
| 5 · RTL and implementation | Require Verilog generation, lint, Yosys synthesis, constraints, timing and utilization reports. Cover FPGA board, clock and pin mapping, tool discovery and programming. | Compare RTL and synthesized logic against common vectors. Trace a timing violation to its path. Verify a known design on a declared physical board and publish tool and board versions. |
| 6 · Distribution | Package early. Verify reproducible builds, install, upgrade, desktop integration, CLI automation, accessibility, licensing and migration. Publish examples, support matrix, limitations and defect reporting. | Run the full suite on clean X11 and Wayland installs from the candidate package. Measure large-design load, editing latency, waveform navigation and repeated-run memory against budgets set in phase 0. |

## First implementation slice

Use a hierarchical FIFO with a deliberately failing test as the first shared fixture. Record its expected netlist and failing cycle. Build the Design view first, then connect one failing result to its trace and schematic net before expanding the remaining views.

From phase 3 onward, each run records the design snapshot, test inputs, models, seed where applicable, settings, tool versions, logs and results. Mark results stale after input changes. A teammate must be able to replay the run through the CLI and reproduce the verdict within declared tolerances.

## Phase 5 execution order

Verilog is the required HDL for 1.0. Existing VHDL support remains experimental. GHDL checks are optional until a later release.

Keep one implementation pipeline in `logisim-hdl` for the CLI and GPUI Build view. Each stage consumes the previous stage's artifacts. Board profiles describe resources and electrical limits. Backend code owns executable arguments and supported device combinations. Board files cannot supply commands.

| Stage | Agent assignment | Required evidence before handoff |
|---|---|---|
| 5A | Verilog generation and verification | Connect child instances, D flip-flops and registers. Reject recursion, unsupported configurations and invalid wiring before export. Compare schematic, generated Verilog, reference RTL and synthesized FIFO outputs at public ports. Inject a logic fault and prove the comparison fails. |
| 5B | Process runner and reports | Snapshot inputs in a fresh directory. Record tool versions, arguments, exit status, logs, seed and hashes. Exercise missing tools, cancellation, malformed reports and replay. Never reuse output from another run. |
| 5C | Board and constraint models | Bind logical signals to physical resources. Reject unknown ports, unassigned signals, duplicate pins, incompatible voltages and unsupported constraints. Verify PCF and LPF against documented board revisions. Keep BASYS3 XML compatibility separate from bitstream support. |
| 5D | Two independent device integrations | Route and pack the FIFO self-test from exported Verilog and directly from the schematic plus Verilog wrapper on both boards. Verify utilization, per-clock timing and path endpoints. At 500 MHz the iCEstick fixture must report the failing path and produce no usable bitstream. |
| 5E | Desktop and CLI integration | Select a board, inspect assignments, run, cancel, retry and trace a diagnostic to source. Match CLI and desktop results. After editing the board, design or constraints, mark affected results stale and disable programming. |
| 5F | Physical acceptance | Confirm board revision, programmer, target and fresh bitstream hash before authorized programming. On the iCEstick observe LED1 heartbeat, LED2 pass and LED3 clear. Verify a fault fixture changes the pass and fault indicators. Record observations and versions. Replay must never program hardware. |

| Board | Synthesis | Placement and routing | Packing | 1.0 gate |
|---|---|---|---|---|
| iCEstick HX1K TQ144 | Yosys `synth_ice40` | nextpnr-ice40, PCF, 12 MHz | icepack | Toolchain and physical test |
| ULX3S ECP5 85F CABGA381 | Yosys `synth_ecp5` | nextpnr-ecp5, LPF, 25 MHz | ecppack | Toolchain test |

Distinguish profile validation, successful toolchain runs and physical verification per board revision. Keep native placement artifacts and source mappings for later FPGA floorplanning. After 1.0, add Gowin and more programmers, then read-only placement and routing views. Enable placement edits only when the backend can enforce the constraints and rerun routing and timing.

## Release gate

Require algorithm tests, reference comparisons and native desktop evidence for supported workflows. Block release on crashes, data loss, silent connectivity changes, incorrect verdicts or blocked workflows. Publish remaining limitations. Full ASIC physical design, extraction, DRC/LVS and foundry sign-off are outside the proposed 1.0 scope.

Assign independent Hydrogen High agents disjoint files and one acceptance test per task. Integrate shared interfaces before parallel backend work. Each handoff includes changed files, commands, expected and observed results, artifacts and open limitations. After integration, fresh reviewers must inspect the candidate and reproduce failures independently. Correct each release blocker, add a regression check and rerun affected gates on the packaged candidate before sign-off.

### Phase 1 verification

Phase 1 passed the desktop acceptance checks on the development build. Release packaging and clean-machine sign-off remain in milestone 6.

| Area | Current evidence |
|---|---|
| Window management | X11 with Xfwm and native Wayland under nested GNOME exercised launch, title-bar drag, edge resize, minimize, maximize and restore, fullscreen entry and exit, and multiple project windows. Closing a dirty project exercised cancellation and discard. The Wayland save-and-close check verified the saved circuit file. |
| Narrow layout and scaling | Checked the 640 × 480 logical minimum at 100%, 125%, 150%, 175%, and 200%. Used overflowing circuit tabs, a 40-item circuit picker, and an oversized placement toolbar to check that keyboard focus scrolls hidden items into view. |
| Text and keyboard editing | Used the keyboard to open menus, search for parts, place gates, wire them, edit an inspector field, and save. The saved XML was checked for the added gates, wires, and property values. Word selection and deletion plus grouped text undo and redo passed in search and the inspector on X11 and native Wayland. Mouse drag selection replaced the selected word in an inspector label on both backends. Dead-key composition saved `café` after undo and redo on both backends. The save-path field kept the caret visible while editing a path wider than the dialog. |
| Themes and preferences | Viewed an RC transient and a digital clock trace in both themes. Verified that a window restart restored the grid setting and a dragged sidebar width. |

The desktop currently uses GPUI 0.2.2. Logisim did not register with the Linux AT-SPI accessibility bus in either the X11 or the nested GNOME Wayland test. A GTK control app registered in both sessions. Keyboard navigation and visible focus are available. Screen readers cannot discover the workbench controls through AT-SPI in this build.

# Elastic FIFO RTL

Verilog-2001 implementation of `examples/fifo/elastic_fifo.circ`.

## Files

- `elastic_fifo.v`: `fifo_ctrl` and `elastic_fifo_1entry` (1-entry, 4-bit elastic FIFO with async active-high `rst`).
- `tb_elastic_fifo.v`: Self-checking testbench with a cycle-by-cycle reference model and optional `+TRACE_FILE=<path>` logging.
- `verify_synth.sh`: Synthesizes `elastic_fifo_1entry` with Yosys, simulates both pre- and post-synthesis netlists with Icarus Verilog (`iverilog`/`vvp`), and diffs their vector traces.

## Run Verification

```bash
bash examples/fifo/rtl/verify_synth.sh
```

Generated artifacts (`synth_elastic_fifo.v`, `.vvp`, `.trace`) are written to `examples/fifo/rtl/build/`.

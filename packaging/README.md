# Linux Packaging & Installation

This directory contains scripts and desktop integration files for packaging a prebuilt `logisim-evolution-rs` Linux binary into a deterministic `.tar.gz` archive.

## Contents

- `package-linux.sh` — Packages a prebuilt binary and desktop assets into `dist/logisim-evolution-rs-<version>-linux-<arch>.tar.gz` (plus `.sha256`).
- `smoke-test.sh` — Verifies checksum, archive layout, `--help`/`--version`, `.desktop` metadata, and `install.sh` / `--uninstall`.
- `linux/install.sh` — Installs or uninstalls the binary, `.desktop` entry, SVG icon, and `.circ` MIME definition.
- `linux/logisim-evolution-rs.desktop` — Freedesktop application entry.
- `linux/logisim-evolution-rs.svg` — Scalable application icon.
- `linux/logisim-evolution-rs.xml` — Shared MIME info for `*.circ` files (`application/x-logisim-circ`).

## Build a Deterministic Archive

Ensure the release binary is already built (e.g. `cargo build --release -p logisim-app`), then run:

```bash
bash packaging/package-linux.sh
```

Common options:

```bash
bash packaging/package-linux.sh \
  --bin target/release/logisim-evolution-rs \
  --out-dir dist \
  --version 5.2.0-dev
```

Determinism is enforced via `LC_ALL=C`, `TZ=UTC`, `SOURCE_DATE_EPOCH` (default `0`), GNU `tar --sort=name --mtime=... --owner=0 --group=0 --numeric-owner`, and `gzip -n -9`.

## Run Smoke Tests

```bash
bash packaging/smoke-test.sh dist/logisim-evolution-rs-5.2.0-dev-linux-x86_64.tar.gz
```

## Install from Extracted Archive

User-local install (default `~/.local`):

```bash
tar -xzf logisim-evolution-rs-*.tar.gz
cd logisim-evolution-rs-*/
./install.sh
```

System-wide install:

```bash
sudo ./install.sh --prefix /usr/local
```

Uninstall:

```bash
./install.sh --uninstall
# or with custom prefix:
./install.sh --prefix /usr/local --uninstall
```

### Installed Verilog example

Install Icarus Verilog (tested with 12.0) and put `iverilog` and `vvp` on PATH.
Run only trusted HDL. Simulation executes code without sandboxing. For a custom
installation replace the prefix below.

```bash
prefix="$HOME/.local"
app="$prefix/bin/logisim-evolution-rs"
cd "$prefix/share/logisim-evolution-rs/examples/fifo"
"$app" --lint-verilog --top elastic_fifo_1entry rtl/elastic_fifo.v
"$app" --simulate-verilog --top ports_tb rtl/elastic_fifo.v ice40/ports_tb.v
```

Expect `PASS: 87 cycles verified, 0 errors`. Open `elastic_fifo.circ` to try
`fifo_pass.vec` and `fifo_fail.vec`. Board profiles are in
`$prefix/share/logisim-evolution-rs/boards`. Copy samples to your workspace
before editing. Installation leaves differing files in place and uninstall
removes only samples matching the extracted archive.

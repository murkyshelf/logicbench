#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: $0 <cli-executable> [--ecp5]" >&2
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ] || [ -z "${1:-}" ]; then
  usage
  exit 2
fi

app="$1"
run_ecp5=0
if [ "$#" -eq 2 ]; then
  if [ "$2" = "--ecp5" ]; then
    run_ecp5=1
  else
    echo "Error: unknown argument '$2' (expected --ecp5)" >&2
    usage
    exit 2
  fi
fi

if [[ "$app" == */* ]]; then
  if [ ! -x "$app" ]; then
    echo "Error: CLI executable not found or not executable: $app" >&2
    exit 2
  fi
  app="$(cd "$(dirname "$app")" && pwd)/$(basename "$app")"
else
  if ! app_resolved="$(command -v "$app")"; then
    echo "Error: CLI executable not found in PATH: $app" >&2
    exit 2
  fi
  app="$app_resolved"
fi

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"
cd "$repo_root"

if ! command -v python3 >/dev/null 2>&1; then
  fail "python3 is required to inspect run.json"
fi

fifo_rtl="examples/fifo/rtl/elastic_fifo.v"
ice40_top="examples/fifo/ice40/selftest.v"

for req_file in "$fifo_rtl" "$ice40_top"; do
  if [ ! -f "$req_file" ]; then
    fail "required repo file missing: $repo_root/$req_file"
  fi
done

tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/fpga-smoke.XXXXXX")"
cleanup() {
  rm -rf "$tmp_root"
}
trap cleanup EXIT

run_expect_success() {
  local label="$1"
  shift
  local log_file="$tmp_root/${label}.log"
  echo "==> $label"
  if ! "$@" >"$log_file" 2>&1; then
    cat "$log_file" >&2
    fail "$label: expected exit code 0, got non-zero"
  fi
}

run_expect_failure() {
  local label="$1"
  shift
  local log_file="$tmp_root/${label}.log"
  echo "==> $label (expect failure)"
  if "$@" >"$log_file" 2>&1; then
    cat "$log_file" >&2
    fail "$label: expected non-zero exit code, but command succeeded"
  fi
}

require_nonempty_files() {
  local dir="$1"
  shift
  local name
  for name in "$@"; do
    if [ ! -f "$dir/$name" ] || [ ! -s "$dir/$name" ]; then
      fail "expected non-empty artifact '$dir/$name'"
    fi
  done
}

require_log_match() {
  local label="$1"
  local pattern="$2"
  local log_file="$tmp_root/${label}.log"
  if ! grep -Eq -- "$pattern" "$log_file"; then
    cat "$log_file" >&2
    fail "$label: log did not match expected diagnostic /$pattern/"
  fi
}

check_run_json() {
  local run_json="$1"
  local exp_status="$2"
  local exp_stages="$3"
  local exp_bitstream="${4:-}"
  if ! python3 - "$run_json" "$exp_status" "$exp_stages" "$exp_bitstream" <<'PY'
import json, sys
from pathlib import Path

path, exp_status, exp_stages_raw, exp_bitstream = sys.argv[1:5]
with open(path, encoding="utf-8") as f:
    data = json.load(f)

if data.get("status") != exp_status:
    raise SystemExit(f"{path}: expected status {exp_status!r}, got {data.get('status')!r}")

bitstream = data.get("bitstream")
if exp_bitstream:
    if data.get("board_profile") != "board.json":
        raise SystemExit(f"{path}: missing board snapshot reference")
    expected_board = {"bitstream.bin": "icestick-hx1k", "bitstream.bit": "ulx3s-85f"}[exp_bitstream]
    profile = json.loads(Path(path).with_name("board.json").read_text())
    if profile != json.loads(Path("boards", expected_board + ".json").read_text()):
        raise SystemExit(f"{path}: board snapshot differs from {expected_board}")
    if bitstream != exp_bitstream:
        raise SystemExit(f"{path}: expected bitstream {exp_bitstream!r}, got {bitstream!r}")
    if data.get("error") is not None:
        raise SystemExit(f"{path}: expected null error, got {data.get('error')!r}")
else:
    if bitstream is not None:
        raise SystemExit(f"{path}: expected null bitstream, got {bitstream!r}")
    if not data.get("error"):
        raise SystemExit(f"{path}: expected non-empty error")

exp_stages = [s.split(":", 1) for s in exp_stages_raw.split(",") if s]
stages = data.get("stages")
if not isinstance(stages, list) or len(stages) != len(exp_stages):
    raise SystemExit(f"{path}: expected {len(exp_stages)} stages, got {stages!r}")

for idx, (stage, (exp_name, exp_opts)) in enumerate(zip(stages, exp_stages)):
    name, st, rc = stage.get("name"), stage.get("status"), stage.get("exit_code")
    if name != exp_name or st != exp_opts:
        raise SystemExit(f"{path}: stage {idx} expected {exp_name}:{exp_opts}, got {name}:{st}")
    if st == "succeeded" and rc != 0:
        raise SystemExit(f"{path}: stage {name} succeeded with exit_code {rc!r}")
    if st == "failed":
        # A successful process can still produce an invalid result.
        validation_error = {
            "synth": "failed to write FPGA constraints after synthesis: unknown port 'led99'",
            "route": "timing check failed before packing:",
        }.get(name)
        if not isinstance(rc, int) or (rc == 0 and not (validation_error and data["error"].startswith(validation_error))):
            raise SystemExit(f"{path}: unexpected {name} failure with exit_code {rc!r}")
        if data.get("top") == "wrong" and rc != 0:
            raise SystemExit(f"{path}: expected successful synthesis and rejection of led99")
PY
  then
    fail "run.json validation failed for '$run_json'"
  fi
}

# 1. Successful iCE40 build (icestick-hx1k)
ice40_ok_dir="$tmp_root/ice40-ok"
run_expect_success \
  "ice40-build-ok" \
  "$app" --build-fpga icestick-hx1k selftest "$ice40_ok_dir" "$fifo_rtl" "$ice40_top"
require_nonempty_files "$ice40_ok_dir" bitstream.bin timing.json run.json board.json
check_run_json "$ice40_ok_dir/run.json" succeeded "synth:succeeded,route:succeeded,pack:succeeded" bitstream.bin

# 2. Failed high-frequency constraint (--freq-mhz 500 before --build-fpga)
ice40_freq_dir="$tmp_root/ice40-high-freq"
run_expect_failure \
  "ice40-high-freq-fail" \
  "$app" --freq-mhz 500 --build-fpga icestick-hx1k selftest "$ice40_freq_dir" "$fifo_rtl" "$ice40_top"
require_log_match "ice40-high-freq-fail" "route stage failed|timing check failed before packing"
require_log_match "ice40-high-freq-fail" '500(\.0+)? MHz'
require_nonempty_files "$ice40_freq_dir" timing.json run.json
if [ -e "$ice40_freq_dir/bitstream.bin" ] || [ -e "$ice40_freq_dir/pending.bin" ]; then
  fail "ice40-high-freq-fail: bitstream must not be produced on timing failure"
fi
check_run_json "$ice40_freq_dir/run.json" failed "synth:succeeded,route:failed"
python3 - "$ice40_freq_dir" "$tmp_root/ice40-high-freq-fail.log" <<'PY'
import json, sys
from pathlib import Path

directory = Path(sys.argv[1])
timing = json.loads((directory / "timing.json").read_text())
run = json.loads((directory / "run.json").read_text())
((clock, rates),) = timing["fmax"].items()
assert 0 < rates["achieved"] < rates["constraint"] == 500
edge = "posedge " + clock
paths = [p["path"] for p in timing["critical_paths"] if p["from"] == p["to"] == edge]
def delay(path):
    return sum(segment["delay"] for segment in path)
path = max(paths, key=delay)
start, end = path[0]["from"], path[-1]["to"]
for detail in (
    f"{clock}: achieved {rates['achieved']:.2f} MHz, constraint 500.00 MHz",
    f"{start['cell']}.{start['port']} -> {end['cell']}.{end['port']}",
    f"delay {delay(path):.3f} ns",
):
    assert detail in run["timing"], f"Missing timing detail: {detail}"
assert run["timing"] in run["error"]
assert run["timing"] in Path(sys.argv[2]).read_text()
# nextpnr reports indexed nets, while Yosys stores their source on the bus.
design = json.loads((directory / "design.json").read_text())["modules"]["selftest"]
counter = next(i for i, line in enumerate((directory / "1.v").read_text().splitlines(), 1)
               if "cycles <= cycles + 1;" in line)
source = f"1.v:{counter}"
assert source in run["source_locations"] and source in run["timing"]
assert len(set(run["source_locations"])) == len(run["source_locations"])
assert any(source + "." in design["netnames"].get(segment.get("net", "").split("[")[0], {})
           .get("attributes", {}).get("src", "") for segment in path)
PY

# 3. Failed missing top module
ice40_missing_top_dir="$tmp_root/ice40-missing-top"
run_expect_failure \
  "ice40-missing-top-fail" \
  "$app" --build-fpga icestick-hx1k missing_top_module "$ice40_missing_top_dir" "$fifo_rtl" "$ice40_top"
require_log_match "ice40-missing-top-fail" "synth stage failed"
require_log_match "ice40-missing-top-fail" "Module .*missing_top_module.* not found"
require_nonempty_files "$ice40_missing_top_dir" run.json
check_run_json "$ice40_missing_top_dir/run.json" failed "synth:failed"

# 4. Failed unknown board
ice40_unknown_board_dir="$tmp_root/ice40-unknown-board"
run_expect_failure \
  "ice40-unknown-board-fail" \
  "$app" --build-fpga unknown-board selftest "$ice40_unknown_board_dir" "$fifo_rtl" "$ice40_top"
require_log_match "ice40-unknown-board-fail" "unsupported FPGA board 'unknown-board'"
if [ -e "$ice40_unknown_board_dir" ]; then
  fail "ice40-unknown-board-fail: output directory must not be created"
fi

# 5. Repeated run-directory refusal and previous artifacts preserved unchanged
prev_bitstream="$tmp_root/prev-bitstream.bin"
prev_run_json="$tmp_root/prev-run.json"
cp "$ice40_ok_dir/bitstream.bin" "$prev_bitstream"
cp "$ice40_ok_dir/run.json" "$prev_run_json"

run_expect_failure \
  "ice40-repeated-dir-refusal" \
  "$app" --build-fpga icestick-hx1k selftest "$ice40_ok_dir" "$fifo_rtl" "$ice40_top"
require_log_match "ice40-repeated-dir-refusal" "output directory .* already exists"

if [ ! -f "$ice40_ok_dir/bitstream.bin" ] || ! cmp -s "$prev_bitstream" "$ice40_ok_dir/bitstream.bin"; then
  fail "ice40-repeated-dir-refusal: previous bitstream.bin was removed or modified"
fi
if [ ! -f "$ice40_ok_dir/run.json" ] || ! cmp -s "$prev_run_json" "$ice40_ok_dir/run.json"; then
  fail "ice40-repeated-dir-refusal: previous run.json was removed or modified"
fi

# 6. A legal Verilog output with no matching board resource must fail after Yosys.
wrong_dir="$tmp_root/wrong-port"
echo "module wrong(input clki, output led99); assign led99=clki; endmodule" > "$tmp_root/wrong.v"
run_expect_failure "ice40-wrong-port" \
  "$app" --build-fpga icestick-hx1k wrong "$wrong_dir" "$tmp_root/wrong.v"
require_log_match "ice40-wrong-port" "failed to write FPGA constraints after synthesis"
require_nonempty_files "$wrong_dir" design.json run.json
check_run_json "$wrong_dir/run.json" failed "synth:failed"
if [ -e "$wrong_dir/bitstream.bin" ] || [ -e "$wrong_dir/pending.bin" ]; then
  fail "ice40-wrong-port: unexpected bitstream"
fi

# 7. Optional ECP5 build (ulx3s-85f), no programming
if [ "$run_ecp5" -eq 1 ]; then
  ecp5_ok_dir="$tmp_root/ecp5-ok"
  run_expect_success \
    "ecp5-build-ok" \
    "$app" --build-fpga ulx3s-85f selftest "$ecp5_ok_dir" "$fifo_rtl" "$ice40_top"
  require_nonempty_files "$ecp5_ok_dir" bitstream.bit timing.json run.json board.json
  check_run_json "$ecp5_ok_dir/run.json" succeeded "synth:succeeded,route:succeeded,pack:succeeded" bitstream.bit
fi

echo "PASS: fpga-smoke completed successfully"

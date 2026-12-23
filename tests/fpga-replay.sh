#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 || ( $# -eq 2 && $2 != --ecp5 ) ]]; then
    echo "Usage: $0 CLI [--ecp5]" >&2
    exit 2
fi
app=$(realpath "$1")
fifo=$(cd "$(dirname "$0")/../examples/fifo" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

check_board() {
    local board=$1 artifact=bitstream.$2
    "$app" --build-fpga "$board" selftest original --toplevel-circuit elastic_fifo_1entry \
        "$fifo/elastic_fifo.circ" "$fifo/ice40/selftest.v"
    mv original "$board"
    "$app" --replay-fpga "$board/run.json" "repeat-$board"
    test -s "$board/$artifact"
    cmp "$board/$artifact" "repeat-$board/$artifact"
    python3 - "$board" <<'PY'
import hashlib, json, sys
from pathlib import Path
original = Path(sys.argv[1])
for directory in (original, Path("repeat-" + original.name)):
    run = json.loads((directory / "run.json").read_text())
    assert run["status"] == "succeeded" and run["schema_version"] == run["seed"] == 1
    assert len(run["tool_versions"]) >= 3 and all(run["tool_versions"].values())
    hashes = run["input_sha256"]
    for name in ["board.json", *run["sources"]]:
        assert hashes[name] == hashlib.sha256((directory / name).read_bytes()).hexdigest()
    assert run["bitstream_sha256"] == hashlib.sha256((directory / run["bitstream"]).read_bytes()).hexdigest()
PY
}
check_board icestick-hx1k bin
if [[ ${2:-} == --ecp5 ]]; then check_board ulx3s-85f bit; fi

# The raw Verilog path snapshots numbered inputs, without a generated circuit directory.
"$app" --freq-mhz 15 --build-fpga icestick-hx1k selftest raw \
    "$fifo/rtl/elastic_fifo.v" "$fifo/ice40/selftest.v"
"$app" --replay-fpga raw/run.json raw-repeat
cmp raw/bitstream.bin raw-repeat/bitstream.bin
python3 - <<'PY'
import json
with open("raw-repeat/run.json") as f:
    run = json.load(f)
assert run["frequency_mhz"] == 15 and run["sources"] == ["0.v", "1.v"]
PY

reject() {
    local code=$1 rc=0 destination=$3
    shift
    "$app" --replay-fpga "$@" >log 2>&1 || rc=$?
    if [[ $rc != "$code" ]] || [[ $destination == reject-* && -e $destination/bitstream.bin ]]; then
        echo "$(<log)" >&2
        echo "Expected rejection $code, got $rc for $*" >&2
        exit 1
    fi
}

run=icestick-hx1k/run.json
reject 2 "$run" rejected extra.v
reject 2 "$run" rejected --version
reject 255 "$run" repeat-icestick-hx1k
PATH="$work/empty" reject 255 "$run" reject-missing
grep -Fq 'unavailable tool' log
test ! -e reject-missing
python3 - "$run" <<'PY'
import json, sys, shutil
from pathlib import Path
src = Path(sys.argv[1]).parent
for case in ["failed", "version", "traversal", "corrupt", "symlink", "hash", "tool", "command", "frequency"]:
    root = Path(case)
    shutil.copytree(src, root)
    manifest = root / "run.json"
    run = json.loads(manifest.read_text())
    name = run["sources"][0]
    target = root / name
    if case == "hash": run["bitstream_sha256"] = "0" * 64
    if case == "frequency": run["frequency_mhz"] += 1
    if case == "tool": run["tool_versions"]["yosys"] = "unknown test build"
    if case == "failed": run["status"] = "failed"
    if case == "version": run["schema_version"] = 999
    if case == "traversal":
        other = "../" + str(src / name)
        run["sources"][0] = other
        run["input_sha256"][other] = run["input_sha256"].pop(name)
    if case == "corrupt": target.write_text(target.read_text() + "\n")
    if case == "symlink":
        target.unlink()
        target.symlink_to((src / name).resolve())
    if case == "command":
        run["stages"][0].update(command="touch", args=[str(Path("executed").absolute())])
    manifest.write_text(json.dumps(run))
PY
for case in failed version traversal corrupt symlink tool; do
    reject 255 "$case/run.json" "reject-$case"
done
reject 255 frequency/run.json reject-frequency
grep -Fq 'snapshot settings SHA256 mismatch' log
test ! -e reject-frequency
reject 255 hash/run.json reject-hash
grep -Fq 'replay bitstream SHA256 mismatch' log
if [[ -e reject-hash/pending.bin ]]; then
    echo "Hash mismatch left an unverified pending bitstream" >&2
    exit 1
fi
python3 - <<'PY'
import json
with open("reject-hash/run.json") as f:
    run = json.load(f)
assert run["status"] == "failed" and run["stages"][-1]["name"] == "pack"
assert run["bitstream"] is None and run["bitstream_sha256"] is None
PY
rc=0
"$app" --replay-fpga command/run.json safe >log 2>&1 || rc=$?
test ! -e executed
if [[ $rc == 0 ]]; then cmp safe/bitstream.bin icestick-hx1k/bitstream.bin; else test "$rc" == 255; fi
echo "PASS: relocated FPGA replay, identical bitstreams, validation and command isolation"

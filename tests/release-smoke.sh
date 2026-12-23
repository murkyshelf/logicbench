#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
app=$(realpath "${1:-target/debug/logisim-evolution-rs}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fifo=examples/fifo
"$app" --new-file-format "$fifo/elastic_fifo.circ" "$work/reopened.circ"
for design in "$fifo/elastic_fifo.circ" "$work/reopened.circ"; do
    "$app" "$design" -w main "$fifo/fifo_pass.vec" | grep -F '13/13 passed'
    status=0
    "$app" "$design" -w main "$fifo/fifo_fail.vec" > "$work/out" 2>"$work/err" || status=$?
    test "$status" -eq 255
    grep -F '4/6 passed' "$work/out"
    grep -F "FAIL row 4 (set=1 seq=4) pin 'in_ready': expected 1, got 0" "$work/err"
    grep -F "FAIL row 6 (set=1 seq=6) pin 'out_data': expected 0101, got 1010" "$work/err"
    test "$(grep -c '^FAIL' "$work/err")" -eq 2
done
printf 'thevenin' >"$work/backend"
cat >"$work/input.cir" <<'CIR'
* divider
V1 in 0 10
R1 in out 1k
R2 out 0 4k
.op
.end
CIR
"$app" --spice-worker "$work"
test -s "$work/output.raw"
grep -q '"backend":"thevenin"' "$work/report.json"
"$app" "$work/input.cir" --spice auto --spice-backend thevenin | grep -F 'v(out) = 8.000000'
"$fifo/rtl/verify_synth.sh"

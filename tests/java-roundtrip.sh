#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
app=$(realpath "${1:-target/debug/logisim-evolution-rs}")
jar=(../logisim-evolution/build/libs/*-all.jar)
test "${#jar[@]}" = 1 && test -f "${jar[0]}" || { echo 'Build the pinned sibling with ./gradlew shadowJar' >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
java_cmd=(timeout 45s xvfb-run -a java -Djava.util.prefs.userRoot="$work/prefs" -jar "${jar[0]}")
"$app" --new-file-format examples/fifo/elastic_fifo.circ "$work/from-rust.circ"
"${java_cmd[@]}" --new-file-format "$work/from-rust.circ" "$work/from-java.circ"
"$app" "$work/from-java.circ" -w main examples/fifo/fifo_pass.vec | grep -F '13/13 passed'
"${java_cmd[@]}" --test-vector main examples/fifo/fifo_pass.vec "$work/from-rust.circ" >"$work/pass" 2>&1
grep -F 'Passed: 13, Failed: 0' "$work/pass"
status=0
"${java_cmd[@]}" --test-vector main examples/fifo/fifo_fail.vec "$work/from-rust.circ" >"$work/fail" 2>&1 || status=$?
cat "$work/fail"
test "$status" != 124
grep -F 'Passed: 4, Failed: 2' "$work/fail"
grep -F 'Error on test vector 4 (set 1, sequence 4,' "$work/fail"
grep -F 'in_ready = 0 (expected 1)' "$work/fail"
grep -F 'Error on test vector 6 (set 1, sequence 6,' "$work/fail"
grep -F 'out_data = 1010 (expected 0101)' "$work/fail"

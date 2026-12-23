#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<EOF
Usage: $(basename "$0") <archive.tar.gz>

Run non-interactive smoke checks against a packaged logisim-evolution-rs Linux archive:
  1. Verify .sha256 checksum if present
  2. Extract archive and verify expected files and permissions
  3. Run binary --help and --version checks
  4. Validate .desktop entry (desktop-file-validate if available)
  5. Test install.sh and install.sh --uninstall in a temporary prefix
EOF
}

if [[ $# -ne 1 || "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  usage
  [[ $# -eq 1 ]] && exit 0 || exit 2
fi

ARCHIVE_PATH="$(cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")"
if [[ ! -f "$ARCHIVE_PATH" ]]; then
  echo "Error: archive not found: $ARCHIVE_PATH" >&2
  exit 1
fi

if [[ -f "${ARCHIVE_PATH}.sha256" ]]; then
  echo "[1/5] Verifying SHA-256 checksum..."
  (
    cd -- "$(dirname -- "$ARCHIVE_PATH")"
    sha256sum -c "$(basename -- "${ARCHIVE_PATH}.sha256")"
  )
else
  echo "[1/5] Skipping SHA-256 check (${ARCHIVE_PATH}.sha256 not found)"
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

EXTRACT_DIR="$WORK_DIR/extract"
PREFIX_DIR="$WORK_DIR/prefix"
mkdir -p "$EXTRACT_DIR" "$PREFIX_DIR"

echo "[2/5] Extracting archive and checking layout..."
tar -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR"

ROOT_DIR="$(find "$EXTRACT_DIR" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
if [[ -z "$ROOT_DIR" ]]; then
  echo "Error: archive did not contain a top-level directory" >&2
  exit 1
fi

for req in \
  "bin/logisim-evolution-rs" \
  "install.sh" \
  "README.md" \
  "share/applications/logisim-evolution-rs.desktop" \
  "share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg" \
  "share/mime/packages/logisim-evolution-rs.xml"; do
  if [[ ! -e "$ROOT_DIR/$req" ]]; then
    echo "Error: missing expected archive entry: $req" >&2
    exit 1
  fi
done

if [[ ! -x "$ROOT_DIR/bin/logisim-evolution-rs" ]]; then
  echo "Error: bin/logisim-evolution-rs is not executable" >&2
  exit 1
fi

echo "[3/5] Running CLI smoke checks (--help, --version)..."
"$ROOT_DIR/bin/logisim-evolution-rs" --help >/dev/null
"$ROOT_DIR/bin/logisim-evolution-rs" --version

echo "[4/5] Validating desktop integration files..."
DESKTOP_FILE="$ROOT_DIR/share/applications/logisim-evolution-rs.desktop"
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$DESKTOP_FILE"
else
  grep -q '^\[Desktop Entry\]$' "$DESKTOP_FILE"
  grep -q '^Exec=logisim-evolution-rs' "$DESKTOP_FILE"
  grep -q '^Icon=logisim-evolution-rs$' "$DESKTOP_FILE"
fi

echo "[5/5] Testing install.sh and --uninstall in temporary prefix..."
bash "$ROOT_DIR/install.sh" --prefix "$PREFIX_DIR"
test -x "$PREFIX_DIR/bin/logisim-evolution-rs"
test -f "$PREFIX_DIR/share/applications/logisim-evolution-rs.desktop"
test -f "$PREFIX_DIR/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg"
test -f "$PREFIX_DIR/share/mime/packages/logisim-evolution-rs.xml"

data=share/logisim-evolution-rs
assets=(examples/fifo/{elastic_fifo.circ,fifo_pass.vec,fifo_fail.vec,rtl/elastic_fifo.v,ice40/ports_tb.v,ice40/selftest.v} boards/{icestick-hx1k,ulx3s-85f}.json)
for asset in "${assets[@]}"; do
  cmp "$ROOT_DIR/$data/$asset" "$PREFIX_DIR/$data/$asset"
done
test ! -e "$ROOT_DIR/$data/examples/fifo/rtl/build"
bash "$ROOT_DIR/install.sh" --prefix "$PREFIX_DIR" --uninstall
for asset in "${assets[@]}"; do
  test ! -e "$PREFIX_DIR/$data/$asset"
done
custom="$PREFIX_DIR/$data/boards/icestick-hx1k.json"
mkdir -p "$(dirname "$custom")"
echo local > "$custom"
bash "$ROOT_DIR/install.sh" --prefix "$PREFIX_DIR"
bash "$ROOT_DIR/install.sh" --prefix "$PREFIX_DIR" --uninstall
grep -qx local "$custom"
test ! -e "$PREFIX_DIR/bin/logisim-evolution-rs"
test ! -e "$PREFIX_DIR/share/applications/logisim-evolution-rs.desktop"

echo "Smoke test passed for $(basename "$ARCHIVE_PATH")"

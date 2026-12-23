#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
UNINSTALL=0

usage() {
  cat <<EOF
Usage: $(basename "$0") [--prefix DIR] [--uninstall]

Install or uninstall logisim-evolution-rs and its Linux desktop integration.

Options:
  --prefix DIR   Target installation prefix (default: \$HOME/.local)
  --uninstall    Remove installed files from PREFIX
  -h, --help     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix)
      [[ $# -ge 2 ]] || { echo "Error: --prefix requires an argument" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --uninstall)
      UNINSTALL=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

refresh_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$PREFIX/share/applications" || true
  fi
  if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database "$PREFIX/share/mime" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" || true
  fi
}

# Only manage known sample paths. Preserve local edits on upgrades and removal.
data=share/logisim-evolution-rs
assets=(examples/fifo/{elastic_fifo.circ,fifo_pass.vec,fifo_fail.vec,rtl/elastic_fifo.v,ice40/ports_tb.v,ice40/selftest.v} boards/{icestick-hx1k,ulx3s-85f}.json)
for dir in "" boards examples examples/fifo examples/fifo/{rtl,ice40}; do
  path="$PREFIX/$data${dir:+/$dir}"
  if [[ -L "$path" ]]; then
    echo "Refusing linked sample directory $path" >&2
    exit 1
  fi
done

if [[ "$UNINSTALL" -eq 1 ]]; then
  for asset in "${assets[@]}"; do
    dest="$PREFIX/$data/$asset"
    if [[ -f "$dest" && ! -L "$dest" ]] && cmp -s "$SCRIPT_DIR/$data/$asset" "$dest"; then
      rm -f -- "$dest"
    fi
  done
  rm -f \
    "$PREFIX/bin/logisim-evolution-rs" \
    "$PREFIX/share/applications/logisim-evolution-rs.desktop" \
    "$PREFIX/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg" \
    "$PREFIX/share/mime/packages/logisim-evolution-rs.xml"
  rm -f "$PREFIX/share/doc/logisim-evolution-rs/README.md"
  refresh_caches
  echo "Uninstalled logisim-evolution-rs from $PREFIX"
  exit 0
fi

for req in \
  "$SCRIPT_DIR/bin/logisim-evolution-rs" \
  "$SCRIPT_DIR/share/applications/logisim-evolution-rs.desktop" \
  "$SCRIPT_DIR/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg" \
  "$SCRIPT_DIR/share/mime/packages/logisim-evolution-rs.xml"; do
  if [[ ! -f "$req" ]]; then
    echo "Error: missing payload file: $req" >&2
    exit 1
  fi
done

for asset in "${assets[@]}"; do
  dest="$PREFIX/$data/$asset"
  if [[ ! -e "$dest" && ! -L "$dest" ]]; then
    install -Dm 0644 "$SCRIPT_DIR/$data/$asset" "$dest"
  elif [[ -L "$dest" || ! -f "$dest" ]] || ! cmp -s "$SCRIPT_DIR/$data/$asset" "$dest"; then
    echo "Keeping existing $dest" >&2
  fi
done

install -d \
  "$PREFIX/bin" \
  "$PREFIX/share/applications" \
  "$PREFIX/share/icons/hicolor/scalable/apps" \
  "$PREFIX/share/mime/packages" \
  "$PREFIX/share/doc/logisim-evolution-rs"

install -m 0755 "$SCRIPT_DIR/bin/logisim-evolution-rs" "$PREFIX/bin/logisim-evolution-rs"
install -m 0644 "$SCRIPT_DIR/share/applications/logisim-evolution-rs.desktop" "$PREFIX/share/applications/logisim-evolution-rs.desktop"
install -m 0644 "$SCRIPT_DIR/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg" "$PREFIX/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg"
install -m 0644 "$SCRIPT_DIR/share/mime/packages/logisim-evolution-rs.xml" "$PREFIX/share/mime/packages/logisim-evolution-rs.xml"

if [[ -f "$SCRIPT_DIR/README.md" ]]; then
  install -m 0644 "$SCRIPT_DIR/README.md" "$PREFIX/share/doc/logisim-evolution-rs/README.md"
fi

refresh_caches
echo "Installed logisim-evolution-rs to $PREFIX"

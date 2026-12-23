#!/usr/bin/env bash
set -euo pipefail

export LC_ALL=C
export TZ=UTC

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"

BIN_PATH="${BIN_PATH:-$REPO_ROOT/target/release/logisim-evolution-rs}"
OUT_DIR="${OUT_DIR:-$REPO_ROOT/dist}"
ARCH="${ARCH:-$(uname -m)}"
VERSION="${VERSION:-}"
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-0}"

usage() {
  cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Create a deterministic Linux .tar.gz archive from a prebuilt logisim-evolution-rs binary.

Options:
  --bin PATH       Path to prebuilt logisim-evolution-rs binary
                   (default: target/release/logisim-evolution-rs)
  --out-dir DIR    Output directory for archive and .sha256 (default: dist)
  --version VER    Override package version (default: parsed from Cargo.toml)
  --arch ARCH      Target architecture label (default: uname -m)
  -h, --help       Show this help message

Environment:
  SOURCE_DATE_EPOCH  Unix timestamp for deterministic mtimes (default: 0)
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin)
      [[ $# -ge 2 ]] || { echo "Error: --bin requires an argument" >&2; exit 2; }
      BIN_PATH="$2"
      shift 2
      ;;
    --out-dir)
      [[ $# -ge 2 ]] || { echo "Error: --out-dir requires an argument" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --version)
      [[ $# -ge 2 ]] || { echo "Error: --version requires an argument" >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --arch)
      [[ $# -ge 2 ]] || { echo "Error: --arch requires an argument" >&2; exit 2; }
      ARCH="$2"
      shift 2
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

if [[ -z "$VERSION" ]]; then
  VERSION="$(awk -F'"' '/^version[[:space:]]*=[[:space:]]*"/ { print $2; exit }' "$REPO_ROOT/Cargo.toml")"
fi

if [[ -z "$VERSION" ]]; then
  echo "Error: could not determine version from Cargo.toml; pass --version" >&2
  exit 1
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Error: prebuilt binary not found: $BIN_PATH" >&2
  exit 1
fi

if ! tar --version 2>/dev/null | grep -q 'GNU tar'; then
  echo "Error: GNU tar is required for --sort=name and deterministic metadata" >&2
  exit 1
fi

PKG_BASENAME="logisim-evolution-rs-${VERSION}-linux-${ARCH}"
ARCHIVE_NAME="${PKG_BASENAME}.tar.gz"

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

STAGE_DIR="$WORK_DIR/$PKG_BASENAME"
install -d \
  "$STAGE_DIR/bin" \
  "$STAGE_DIR/share/applications" \
  "$STAGE_DIR/share/icons/hicolor/scalable/apps" \
  "$STAGE_DIR/share/mime/packages"

install -m 0755 "$BIN_PATH" "$STAGE_DIR/bin/logisim-evolution-rs"
install -m 0755 "$SCRIPT_DIR/linux/install.sh" "$STAGE_DIR/install.sh"
install -m 0644 "$SCRIPT_DIR/linux/logisim-evolution-rs.desktop" \
  "$STAGE_DIR/share/applications/logisim-evolution-rs.desktop"
install -m 0644 "$SCRIPT_DIR/linux/logisim-evolution-rs.svg" \
  "$STAGE_DIR/share/icons/hicolor/scalable/apps/logisim-evolution-rs.svg"
install -m 0644 "$SCRIPT_DIR/linux/logisim-evolution-rs.xml" \
  "$STAGE_DIR/share/mime/packages/logisim-evolution-rs.xml"
install -m 0644 "$SCRIPT_DIR/README.md" "$STAGE_DIR/README.md"

for asset in examples/fifo/{elastic_fifo.circ,fifo_pass.vec,fifo_fail.vec,rtl/elastic_fifo.v,ice40/ports_tb.v,ice40/selftest.v} boards/{icestick-hx1k,ulx3s-85f}.json; do
  install -Dm 0644 "$REPO_ROOT/$asset" "$STAGE_DIR/share/logisim-evolution-rs/$asset"
done

mkdir -p "$OUT_DIR"

tar \
  --sort=name \
  --mtime="@${SOURCE_DATE_EPOCH}" \
  --owner=0 \
  --group=0 \
  --numeric-owner \
  -C "$WORK_DIR" \
  -cf - "$PKG_BASENAME" \
  | gzip -n -9 > "$OUT_DIR/$ARCHIVE_NAME"

(
  cd "$OUT_DIR"
  sha256sum "$ARCHIVE_NAME" > "${ARCHIVE_NAME}.sha256"
)

echo "Created $OUT_DIR/$ARCHIVE_NAME"
echo "Created $OUT_DIR/${ARCHIVE_NAME}.sha256"

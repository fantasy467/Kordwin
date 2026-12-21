#!/usr/bin/env bash
# Kordwin dev sandbox bootstrap (idempotent).
# Installs apt packages + rust targets/components + cargo-bloat.
# Does NOT touch system proxy, does NOT install proxy clients, downloads NO credentials.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
  echo "run as root (sandbox default)" >&2
  exit 1
fi

export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
apt-get install -y --no-install-recommends \
  build-essential pkg-config libssl-dev libsqlite3-dev \
  libgtk-3-dev libsoup-3.0-dev libx11-dev libxkbcommon-dev \
  libwebkit2gtk-4.1-dev \
  xvfb x11-utils fonts-noto-cjk \
  gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64 mingw-w64-common

# rust targets / components (no-op if already installed)
rustup target add x86_64-pc-windows-gnu
rustup component add clippy rustfmt 2>/dev/null || true

# cargo-bloat (optional analysis tool)
if ! command -v cargo-bloat >/dev/null 2>&1; then
  cargo install cargo-bloat --locked
fi

echo "--- verify ---"
rustc -V
cargo -V
rustup target list --installed
command -v Xvfb xdpyinfo x86_64-w64-mingw32-gcc x86_64-w64-mingw32-objdump >/dev/null && echo "tools: ok"
pkg-config --modversion webkit2gtk-4.1 2>/dev/null || echo "webkit2gtk-4.1: MISSING"
echo "bootstrap done."

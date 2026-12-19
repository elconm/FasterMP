#!/bin/bash
# Embedded in egg-sixm-server.json and egg-sixm-server.yml. Those copies are what a panel runs.
# Linux sixm-server, built from this repository. Releases from build 195 also
# ship a Linux build (HOSTING.md, section 10); this compiles it from source with
# the same Rust (rust:1.98.1-bookworm) and `cargo build --locked --release -p sixm-server`.
# Reinstall runs this again and replaces the binary. server.toml, admins.txt,
# resources/, and the key and certificate already in this directory are kept.
set -euo pipefail

progress() {
  if [ -n "${INSTALL_PROGRESS_FILE:-}" ]; then
    printf '%s\n' "$1" > "$INSTALL_PROGRESS_FILE"
  fi
}

cleanup() {
  rm -rf /mnt/server/.sixm-build
}
trap cleanup EXIT

progress "5 Preparing the build"
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends git ca-certificates curl

export GIT_TERMINAL_PROMPT=0
export CARGO_TERM_COLOR=never

BUILD_DIR=/mnt/server/.sixm-build
rm -rf "$BUILD_DIR"

progress "15 Cloning sixm"
REF="${GIT_REF:-}"
if [ -z "$REF" ]; then
  # Empty: the latest release, so the server matches the game players have.
  REF=$(curl -fsSL https://api.github.com/repos/traidy2222/FasterMP/releases/latest | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1) || REF=""
  if [ -z "$REF" ]; then
    echo "Could not find the latest release. Set Git ref to a tag such as p11.197, or to main."
    exit 1
  fi
fi
echo "Building sixm-server from $REF"
git clone --depth 1 --branch "$REF" https://github.com/traidy2222/FasterMP.git "$BUILD_DIR"

cd "$BUILD_DIR"
# The toolchain file also asks for the Windows target; this image's Rust is the same version.
rm -f rust-toolchain.toml

progress "30 Compiling sixm-server"
cargo build --locked --release -p sixm-server

install -m 755 target/release/sixm-server /mnt/server/sixm-server
cd /mnt/server

progress "95 Writing default server files"
# Missing server.toml, admins.txt, and resources only. A reinstall keeps them.
./sixm-server init
# What was built (older releases have no --version).
./sixm-server --version || true

progress "100 Installed"

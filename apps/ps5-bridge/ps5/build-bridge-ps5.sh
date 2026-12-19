#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds sixm-ps5-bridge (apps/ps5-bridge) as a PS5 payload (feature ps5: Rust FreeBSD std + ps5-std-rt, Luau against the SDK's libc++).
# Usage: build-bridge-ps5.sh [default args, one per line in quotes...]   e.g.  build-bridge-ps5.sh 203.0.113.5:30120 --name PS5 --exit-after 180
# Args given here are baked in; /data/sixm-bridge/args.txt on the PS5 (one per line) is read after them.
set -euo pipefail
D="$(cd "$(dirname "$0")/.." && pwd)"   # apps/ps5-bridge
# Where the tools are (override from outside): LLVM 18 (clang, lld, llvm-config) and ps5-payload-sdk v0.50.
B=${LLVM_DIR:-$HOME/leonida-build/llvm/usr/lib/llvm-18}; S=${PS5_PAYLOAD_SDK:-$HOME/leonida-build/ps5-payload-sdk}
[ -x "$S/bin/prospero-clang" ] || { echo "set PS5_PAYLOAD_SDK to ps5-payload-sdk (v0.50)" >&2; exit 1; }
[ -x "$B/bin/llvm-config" ] || { echo "set LLVM_DIR to an LLVM 18 folder (with bin/llvm-config)" >&2; exit 1; }
export LD_LIBRARY_PATH=$B/lib:$(dirname "$B")/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH} PATH=$HOME/.cargo/bin:$S/bin:$B/bin:$PATH LLVM_CONFIG=$B/bin/llvm-config PS5_PAYLOAD_SDK=$S
export CC_x86_64_sie_ps5_std=$S/bin/prospero-clang CXX_x86_64_sie_ps5_std=$S/bin/prospero-clang++ AR_x86_64_sie_ps5_std=$S/bin/prospero-ar CXXSTDLIB_x86_64_sie_ps5_std=c++
export CFLAGS_x86_64_sie_ps5_std="-fPIC -include $D/ps5/stublibs/ps5_extra.h -ffile-prefix-map=$HOME=~"
# Luau reports script errors with longjmp, not C++ throw: the payload's dl_iterate_phdr (ps5-std-rt) reports no
# loaded objects, so the unwinder finds no frames and ANY thrown error aborts the bridge ("phase 1 unwinding").
# Test: tests/robust.sh.
export CXXFLAGS_x86_64_sie_ps5_std="-fPIC -DLUA_USE_LONGJMP=1 -idirafter $S/target/include -ffile-prefix-map=$HOME=~"
export RUSTFLAGS="-Zunstable-options --cfg mio_unsupported_force_waker_pipe --remap-path-prefix=$HOME=~ -Clink-arg=-lc++abi -Clink-arg=-lunwind"
BRIDGE_ARGS="--listen"$'\x1f'"auto"; for x in "$@"; do BRIDGE_ARGS+=$'\x1f'"$x"; done; export BRIDGE_ARGS
cd "$D"
cargo +"${PS5_NIGHTLY:-nightly}" build --release --no-default-features --features "${PS5_FEATURES:-ps5}" -Z build-std=std,panic_abort -Z json-target-spec --target ps5/x86_64-sie-ps5-std.json
E=${CARGO_TARGET_DIR:-$D/../../target}/x86_64-sie-ps5-std/release/sixm-ps5-bridge
[ -f "$E" ] && [ "$(strings "$E" | grep -c "$HOME")" = 0 ] || { echo "home paths in the payload" >&2; exit 1; }
echo "built: $E"

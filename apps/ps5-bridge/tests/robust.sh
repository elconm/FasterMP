#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Repeatable test that a failing client resource cannot take the bridge down (KiwiRP: kiwi_rideau/client.luau:109
# called RegisterNUICallback and the whole bridge aborted). No PS5, no network, no ports: it runs Host's own tests
# (src/host.rs, robust_tests) with test resources that call RegisterNUICallback, throw, fail to load, loop for ever.
#
#   apps/ps5-bridge/tests/robust.sh
#
# Why two builds: the PS5 payload's unwinder finds no frames (ps5-std-rt's dl_iterate_phdr reports no loaded
# objects), so a Luau error that is a C++ throw aborts the process. Feature sim-ps5-unwind gives Linux the same
# unwinder.  1) Luau as the PS5 build makes it (-DLUA_USE_LONGJMP=1): all tests must pass.  2) Luau with C++ throw
# (the old build): must ABORT, which shows the test sees the bug.
set -u
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
T="${CARGO_TARGET_DIR:-$ROOT/target}"
cd "$ROOT" || exit 1
echo "== 1: Luau with longjmp errors (as the PS5 payload), PS5-style unwinder: must pass"
CXXFLAGS="-DLUA_USE_LONGJMP=1" CARGO_TARGET_DIR="$T-sim-longjmp" \
  cargo test -q -p sixm-ps5-bridge --features sim-ps5-unwind robust_tests -- --test-threads=1 || { echo "FAIL: 1"; exit 1; }
echo "== 2: Luau with C++ throw, PS5-style unwinder: must abort (the bug)"
CARGO_TARGET_DIR="$T-sim-throw" cargo test -q -p sixm-ps5-bridge --features sim-ps5-unwind robust_tests -- --test-threads=1 > /tmp/robust-throw.$$ 2>&1
rc=$?
if [ $rc -eq 0 ]; then echo "FAIL: 2 should abort but passed; the simulation no longer shows the bug"; rm -f /tmp/robust-throw.$$; exit 1; fi
grep -q "SIGABRT" /tmp/robust-throw.$$ && echo "ok: it aborted (SIGABRT), as on the PS5" || { echo "FAIL: 2 failed another way:"; tail -20 /tmp/robust-throw.$$; rm -f /tmp/robust-throw.$$; exit 1; }
rm -f /tmp/robust-throw.$$
echo "== 3: normal host build: all of the bridge's tests"
cargo test -q -p sixm-ps5-bridge || { echo "FAIL: 3"; exit 1; }
echo "ROBUST TESTS PASSED"

#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Run a native Linux build per architecture. Source, runtime and compiler
# inputs are read-only. Loopback is available without an external network.
set -eu
cd "$(dirname "$0")/../.."
if [ "$#" -eq 0 ]; then
    set -- amd64 arm64
fi
for arch do
    case "$arch" in
        amd64|arm64) ;;
        *) echo "Unsupported Linux architecture $arch" >&2; exit 2 ;;
    esac
    docker run --rm --platform "linux/$arch" --network none --read-only \
        --tmpfs /tmp:exec,size=3g \
        -v "$PWD/src:/work/src:ro" -v "$PWD/stdlib:/work/stdlib:ro" \
        -v "$PWD/Cargo.toml:/work/Cargo.toml:ro" -v "$PWD/Cargo.lock:/work/Cargo.lock:ro" \
        -w /work rust:1.99.0-bookworm sh -ec '
            uname -m
            rustc -V
            g++ --version | head -1
            cargo build --locked --offline --target-dir /tmp/probe
            python3 stdlib/tests/run.py --compiler /tmp/probe/debug/corboc-rs \
                clock random files public_file public_file_errors sockets reactor
        '
done

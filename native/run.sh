#!/bin/sh
set -eu
cd "$(dirname "$0")"
if command -v cargo >/dev/null 2>&1; then
    exec cargo "$@"
fi
export CARGO_HOME="$(pwd)/../.native-tools/cargo"
export RUSTUP_HOME="$(pwd)/../.native-tools/rustup"
export PATH="$CARGO_HOME/bin:$PATH"
if ! command -v cargo >/dev/null 2>&1; then
    echo 'Rust is required. Install it from https://rustup.rs/.' >&2
    exit 1
fi
exec cargo "$@"

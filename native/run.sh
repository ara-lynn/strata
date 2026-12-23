#!/bin/sh
set -eu
cd "$(dirname "$0")"
tools_dir="$(pwd)/../.native-tools"
if [ -x "$tools_dir/cargo/bin/cargo" ]; then
    export CARGO_HOME="$tools_dir/cargo"
    export RUSTUP_HOME="$tools_dir/rustup"
    export PATH="$CARGO_HOME/bin:$PATH"
fi

if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
    echo 'Install Rustup from https://rustup.rs/ and run rustup toolchain install from the project root.' >&2
    exit 1
fi

required_version=$(sed -n 's/^channel = "\(.*\)"$/\1/p' ../rust-toolchain.toml)
if rust_version=$(rustc --version); then
    case "$rust_version" in
        "rustc $required_version "*) exec cargo "$@" ;;
    esac
    printf 'STRATA requires Rust %s. Found %s.\n' "$required_version" "$rust_version" >&2
fi
echo 'Use a current Rustup and run rustup toolchain install from the project root.' >&2
exit 1

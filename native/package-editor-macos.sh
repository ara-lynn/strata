#!/bin/sh
# A paired developer/portable workspace: two native apps, one game package.
set -eu
cd "$(dirname "$0")"
use_built=false
profile=debug
portable=false
for arg in "$@"; do
    case "$arg" in
        --use-built) use_built=true ;;
        --release) profile=release ;;
        --portable) portable=true ;;
        *) echo "Unknown option: $arg" >&2; exit 1 ;;
    esac
done
if [ "$(uname -s)" != Darwin ]; then
    echo 'This packaging script requires macOS.' >&2
    exit 1
fi
if [ "$use_built" = false ]; then
    if [ "$profile" = release ]; then
        ./run.sh build --locked --offline --release --bins
    else
        ./run.sh build --locked --offline --bins
    fi
fi
python3 tools/package-editor.py "$profile" "$portable"

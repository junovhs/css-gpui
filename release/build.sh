#!/bin/sh
set -eu

root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
tools="$root/target/release-tools"

if [ ! -f "$tools/node_modules/wawoff2/package.json" ]; then
    echo 'Run sh release/setup.sh to install the pinned build tools first.' >&2
    exit 1
fi

python3 "$root/fixtures/neon-glass/build.py" "$tools"
python3 "$root/fixtures/toolbar/build.py" toolbar chroma-field
python3 "$root/fixtures/keyhandoff/build.py" "$tools"

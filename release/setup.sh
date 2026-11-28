#!/bin/sh
set -eu

release=$(CDPATH='' cd "$(dirname "$0")" && pwd)
tools="$release/../target/release-tools"

rustup toolchain install 1.95.0 --profile minimal --no-self-update
mkdir -p "$tools"
cp "$release/package.json" "$release/package-lock.json" "$tools"
npm ci --include=dev --prefix "$tools" --ignore-scripts --no-audit --no-fund

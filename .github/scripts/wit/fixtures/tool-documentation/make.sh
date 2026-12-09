#!/bin/sh
# Rebuilds the fixtures the tool-documentation tests read. Needs wasm-tools and wac.
# Run from this directory; commit what it writes.
set -eu
script=../../tool-documentation.mjs
wasm-tools parse tool.wat -o tool.wasm
wasm-tools component wit wit --wasm -o package.wasm
node "$script" generate package.wasm -o provider.wasm
wac compose compose.wac --dep local:tool=tool.wasm --dep local:docs=provider.wasm -o composed.wasm
wasm-tools validate --features all composed.wasm
node "$script" verify composed.wasm --package package.wasm
rm tool.wasm provider.wasm

#!/bin/sh
# Rebuilds the fixtures the tool-documentation tests read. Run from this
# directory and commit what it writes. The committed fixtures were made with
# wasm-tools 1.258.0 and wac 0.12.0; other versions may encode differently.
set -eu
script=../../tool-documentation.mjs
case "$(wac --version)" in
  "wac-cli 0.12.0") ;;
  *) echo "make.sh: expected wac-cli 0.12.0, found $(wac --version)" >&2; exit 1 ;;
esac
case "$(wasm-tools --version)" in
  "wasm-tools 1.258.0"*) ;;
  *) echo "make.sh: expected wasm-tools 1.258.0, found $(wasm-tools --version)" >&2; exit 1 ;;
esac
wasm-tools parse tool.wat -o tool.wasm
wasm-tools component wit wit --wasm -o package.wasm
node "$script" generate package.wasm -o provider.wasm
wac compose compose.wac --dep local:tool=tool.wasm --dep local:docs=provider.wasm -o composed.wasm
wasm-tools validate --features all composed.wasm
node "$script" verify composed.wasm --package package.wasm
rm tool.wasm provider.wasm

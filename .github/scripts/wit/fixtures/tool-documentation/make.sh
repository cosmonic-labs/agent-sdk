#!/bin/sh
# Builds the fixtures the tool-documentation tests read into out/. Needs
# wasm-tools 1.258.0 and wac 0.12.0; other versions may encode differently.
set -eu
cd "$(dirname "$0")"
script=../../tool-documentation.mjs
case "$(wac --version)" in
  "wac-cli 0.12.0") ;;
  *) echo "make.sh: expected wac-cli 0.12.0, found $(wac --version)" >&2; exit 1 ;;
esac
case "$(wasm-tools --version)" in
  "wasm-tools 1.258.0"*) ;;
  *) echo "make.sh: expected wasm-tools 1.258.0, found $(wasm-tools --version)" >&2; exit 1 ;;
esac
mkdir -p out
wasm-tools parse tool.wat -o out/tool.wasm
wasm-tools component wit wit --wasm -o out/package.wasm
node "$script" generate out/package.wasm -o out/provider.wasm
wac compose compose.wac --dep local:tool=out/tool.wasm --dep local:docs=out/provider.wasm -o out/composed.wasm
wasm-tools validate --features all out/composed.wasm
node "$script" verify out/composed.wasm --package out/package.wasm
rm out/tool.wasm out/provider.wasm

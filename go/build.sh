#!/bin/sh
# Makes engine.wasm.gz, which is not kept on the main branch. Needs Rust with the wasm32-wasip1 target.
set -e
cd "$(dirname "$0")/.."
cargo build --profile web --target wasm32-wasip1 -p ferriskit-wasi
gzip -9nc target/wasm32-wasip1/web/ferriskit-wasi.wasm > go/engine.wasm.gz
cp LICENSE THIRD_PARTY_NOTICES.md go/

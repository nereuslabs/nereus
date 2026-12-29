#!/bin/sh
set -eu

playground_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
rustc --edition 2021 --target wasm32-wasip1 --crate-type cdylib \
  -C opt-level=s -C panic=abort \
  -C link-arg=--initial-memory=65536 -C link-arg=--max-memory=65536 \
  -C link-arg=-z -C link-arg=stack-size=16384 \
  "$playground_dir/guest.rs" -o "$playground_dir/checked-add.wasm"

# Use the same beacon as the core README and the public site.
cp "$playground_dir/../assets/logo.svg" "$playground_dir/lighthouse.svg"

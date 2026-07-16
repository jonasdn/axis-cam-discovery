#!/bin/sh
# Drives `cargo build` from Meson: meson's custom_target doesn't support
# shell operators like `&&`, so building-then-copying the binary needs this
# small wrapper rather than an inline command list.
set -eu

target_dir="$1"
profile="$2"
output="$3"
manifest="$4"

export CARGO_TARGET_DIR="$target_dir"

if [ "$profile" = "release" ]; then
  cargo build --manifest-path "$manifest" --release
else
  cargo build --manifest-path "$manifest"
fi

cp "$target_dir/$profile/axis-cam-finder" "$output"

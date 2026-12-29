#!/bin/sh
set -eu

target=$1
archive=$2
output_dir=$3
target_dir=${CARGO_TARGET_DIR:-target}
host=$(rustc -vV | sed -n 's/^host: //p')

if [ "$host" != "$target" ]; then
  printf 'Expected native Rust host %s, got %s.\n' "$target" "$host" >&2
  exit 1
fi

if [ "$target" = aarch64-unknown-linux-gnu ]; then
  pkg-config --print-errors --exists openssl
fi

cargo build --release --target "$target" --target-dir "$target_dir" -p nereus-cli

mkdir -p "$output_dir"
tar -czf "$output_dir/$archive" -C "$target_dir/$target/release" nereus
(
  cd "$output_dir"
  shasum -a 256 "$archive" > "$archive.sha256"
  shasum -a 256 -c "$archive.sha256"
  if [ "$(tar -tzf "$archive")" != nereus ]; then
    printf 'Expected exactly one top-level nereus executable in %s.\n' "$archive" >&2
    exit 1
  fi
)

smoke_dir=$(mktemp -d "${TMPDIR:-/tmp}/nereus-release.XXXXXXXXXX")
trap 'rm -rf "$smoke_dir"' 0
tar -xzf "$output_dir/$archive" -C "$smoke_dir"
file "$smoke_dir/nereus"
"$smoke_dir/nereus" --version
case "$target" in
  *-apple-darwin) otool -L "$smoke_dir/nereus" ;;
  *-unknown-linux-gnu) ldd "$smoke_dir/nereus" ;;
esac

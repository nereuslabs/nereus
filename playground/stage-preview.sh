#!/bin/sh
set -eu

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
  echo 'Usage: sh playground/stage-preview.sh NEW_DIRECTORY' >&2
  exit 2
fi

destination=$1
case "$destination" in
  /*) ;;
  *) destination=./$destination ;;
esac
if [ -e "$destination" ] || [ -L "$destination" ]; then
  echo "Preview destination already exists: $destination" >&2
  exit 1
fi

playground_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
sh "$playground_dir/build.sh"
mkdir "$destination"

assets='index.html styles.css app.mjs runner.mjs checked-add.wasm'
cleanup() {
  for asset in $assets lighthouse.svg; do
    rm -f "$destination/$asset"
  done
  rmdir "$destination"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

for asset in $assets; do
  cp "$playground_dir/$asset" "$destination/$asset"
done
cp "$playground_dir/../assets/logo.svg" "$destination/lighthouse.svg"
trap - EXIT HUP INT TERM

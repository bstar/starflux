#!/usr/bin/env bash
# This viewer runs a private fixture with sample projects, never live agents.
set -euo pipefail
case "${1-}" in
  -h|--help)
    echo 'Usage: starflux-preview [--reduced-motion]'
    echo 'Open the native STAR/FLUX preview with private sample projects.'
    exit 0 ;;
esac
script="$(readlink -f -- "${BASH_SOURCE[0]}")"
root="$(dirname -- "$(dirname -- "$script")")"
target="$root/target"
viewer="$target/flux-preview/release/flux-native-preview"
if [[ ! -x "$viewer" || ! -x "$target/release/examples/native-source-broker" || ! -f "$target/run-env.sh" ]]; then
  echo 'Build the preview from the STAR/FLUX checkout first:' >&2
  echo './scripts/prepare-runtime' >&2
  echo './scripts/dev build --release --locked --example native-source-broker' >&2
  echo './scripts/dev build --release --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"' >&2
  exit 1
fi
source "$target/run-env.sh"
exec "$viewer" "$@"

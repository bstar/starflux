#!/usr/bin/env bash
# A local view of retained sessions. Sample terminals require --fixture.
set -euo pipefail
script="$(readlink -f -- "${BASH_SOURCE[0]}")"
root="$(dirname -- "$(dirname -- "$script")")"
target="$root/target"
viewer="$target/flux-preview/release/flux-native-preview"
if [[ ! -x "$viewer" || ! -f "$target/run-env.sh" ]]; then
  echo 'Build the preview from the STAR/FLUX checkout first:' >&2
  echo './scripts/prepare-runtime' >&2
  echo './scripts/dev build --release --locked --manifest-path examples/native-projects/Cargo.toml --target-dir "$PWD/target/flux-preview"' >&2
  exit 1
fi
export STARFLUX_HOST_LD_LIBRARY_PATH="${STARFLUX_HOST_LD_LIBRARY_PATH-${LD_LIBRARY_PATH-}}"
export STARFLUX_NATIVE_CONTROLLER="$root/scripts/run-local.sh"
source "$target/run-env.sh"
exec "$viewer" "$@"

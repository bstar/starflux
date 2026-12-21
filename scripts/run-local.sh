#!/usr/bin/env bash
set -euo pipefail
script_path="$(readlink -f -- "${BASH_SOURCE[0]}")"
app_root="$(cd -- "$(dirname -- "$script_path")/.." && pwd)"
if [[ ! -f "$app_root/target/run-env.sh" || ! -x "$app_root/target/release/starflux" ]]; then
  echo "Build STAR/FLUX with ./scripts/dev build --release and ./scripts/prepare-runtime" >&2
  exit 1
fi
# The native window starts this script again with --graphical-relay.
# Only redirect a plain interactive launch, leaving controller and CLI arguments intact.
if [[ $# -eq 0 && ${TERM_PROGRAM:-} == starport && -n ${WAYLAND_DISPLAY:-} &&
      -x "$app_root/target/flux-preview/release/flux-native-preview" ]]; then
  exec "$app_root/scripts/run-native-preview.sh"
fi
# Host programs STAR/FLUX starts (tmux, python3) get the caller's library
# path back instead of the private runtime one below; see src/host_env.rs.
# target/run-env.sh records the rest (and this one, if it is newer).
export STARFLUX_HOST_LD_LIBRARY_PATH="${STARFLUX_HOST_LD_LIBRARY_PATH-${LD_LIBRARY_PATH-}}"
source "$app_root/target/run-env.sh"
exec "$app_root/target/release/starflux" "$@"

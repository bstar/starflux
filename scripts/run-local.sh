#!/usr/bin/env bash
set -euo pipefail
script_path="$(readlink -f -- "${BASH_SOURCE[0]}")"
app_root="$(cd -- "$(dirname -- "$script_path")/.." && pwd)"
# Only local presentation arguments belong here. Leave controllers, CLI
# commands, remote connections and nested terminals on their existing path.
host_window() {
  [[ -z ${SSH_CONNECTION:-}${SSH_CLIENT:-}${SSH_TTY:-}${STARFLUX_WORKSPACE:-}${STARFLUX_PANE:-}${STARFLUX_REMOTE_PATH:-} ]] || return 1
  local graphical=false
  while (( $# )); do
    case $1 in
      --graphical) graphical=true ;;
      --native-terminals) ;;
      --workspace|--frontend|--focus-pane|--focus-pane-epoch|--theme|--shape|--directory|--agent|--app|--desktop-helper|--pane)
        (( $# >= 2 )) || return 1
        shift ;;
      --workspace=*|--frontend=*|--focus-pane=*|--focus-pane-epoch=*|--theme=*|--shape=*|--directory=*|--agent=*|--app=*|--desktop-helper=*|--pane=*) ;;
      *) return 1 ;;
    esac
    shift
  done
  [[ $graphical == true || -n ${WAYLAND_DISPLAY:-}${DISPLAY:-}${KITTY_WINDOW_ID:-} ]]
}

resolve_host_package() {
  local flags out key saved
  # Only the resolver changes directory. The rollout flake reads named
  # unindexed inputs from PWD, so evaluate from this checkout (CONTRIBUTING).
  package="$(
    cd -P -- "$app_root" || exit 1
    unset STARFLUX_ALLOW_CLAUDE
    flags=(--no-update-lock-file --impure)
    out="$(nix eval "${flags[@]}" --raw .#starflux.outPath)" || exit 1
    if [[ -x "$out/bin/starflux" ]]; then
      printf '%s\n' "$out"
    else
      nix build "${flags[@]}" --no-link --print-out-paths .#starflux
    fi
  )"
  # Snapshot the caller before the package wrapper sets private libraries.
  # Match host_env::PRIVATE without sourcing the Cargo runtime.
  for key in LD_LIBRARY_PATH LIBGL_DRIVERS_PATH __EGL_VENDOR_LIBRARY_FILENAMES \
             VK_DRIVER_FILES LIBVA_DRIVERS_PATH ALSA_PLUGIN_DIR GST_PLUGIN_SYSTEM_PATH_1_0; do
    saved="STARFLUX_HOST_$key"
    export "$saved=${!saved-${!key-}}"
  done
}

# The native launcher shares host selection and resolution, but starts its
# own viewer with an explicit controller instead of executing it here.
[[ ${BASH_SOURCE[0]} == "$0" ]] || return 0

if host_window "$@"; then
  resolve_host_package
  exec "$package/bin/starflux" "$@"
fi

if [[ ! -f "$app_root/target/run-env.sh" || ! -x "$app_root/target/release/starflux" ]]; then
  echo "Build STAR/FLUX with ./scripts/dev build --release and ./scripts/prepare-runtime" >&2
  exit 1
fi
# Non-host native windows still use this script for --graphical-relay.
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

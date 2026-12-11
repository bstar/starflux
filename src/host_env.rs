//! Programs from the host (shells in terminals, the programs started in them,
//! python3, applications on SCREEN) must not inherit the private runtime
//! `target/run-env.sh` sets for STAR/FLUX's own graphics: a library path, and
//! Mesa, EGL, Vulkan, VA-API, GStreamer and ALSA plugin paths into the Nix
//! store. A host program that loads those fails to start where the host's
//! glibc is older than Nix's (tmux loading Nix's libsystemd), or does not
//! match the host's drivers: an Xwayland started from a terminal came up
//! without DRI3, and Vulkan games on it drew a black window.
//!
//! `run-env.sh` (and `scripts/run-local.sh`) record the caller's value of
//! each variable as `STARFLUX_HOST_<NAME>`, empty for one that was unset.
use std::{
    ffi::{OsStr, OsString},
    process::Command,
};

/// Present whenever STAR/FLUX runs in its private runtime.
pub const ORIGINAL: &str = "STARFLUX_HOST_LD_LIBRARY_PATH";

/// Every variable `run-env.sh` (or a launcher after it) overrides. Keep in
/// step with `scripts/write-runtime.py`.
pub const PRIVATE: &[&str] = &[
    "LD_LIBRARY_PATH",
    "LIBGL_DRIVERS_PATH",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "VK_DRIVER_FILES",
    "LIBVA_DRIVERS_PATH",
    "ALSA_PLUGIN_DIR",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
];

/// The host's value of each private variable (`None`: unset), or nothing
/// when STAR/FLUX is not in its private runtime.
pub fn restored() -> Vec<(&'static str, Option<OsString>)> {
    restored_from(|key| std::env::var_os(key))
}

fn restored_from(get: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, Option<OsString>)> {
    if get(ORIGINAL).is_none() {
        return Vec::new();
    }
    PRIVATE
        .iter()
        .map(|key| {
            (
                *key,
                get(&format!("STARFLUX_HOST_{key}")).filter(|v| !v.is_empty()),
            )
        })
        .collect()
}

/// Give a command the host's environment back; see [`restored`].
pub fn apply(command: &mut Command) {
    for (key, value) in restored() {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
}

/// The same for a command run on a pseudo-terminal.
pub fn apply_pty(command: &mut portable_pty::CommandBuilder) {
    for (key, value) in restored() {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
}

/// A command for a host program, with the caller's original environment.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    apply(&mut command);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn restore(vars: &[(&str, &str)]) -> HashMap<&'static str, Option<String>> {
        let vars: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        restored_from(|key| vars.get(key).cloned())
            .into_iter()
            .map(|(k, v)| (k, v.map(|v| v.into_string().unwrap())))
            .collect()
    }

    #[test]
    fn outside_the_private_runtime_nothing_changes() {
        assert!(restore(&[("LIBGL_DRIVERS_PATH", "/nix/store/m/lib/dri")]).is_empty());
    }

    #[test]
    fn host_values_come_back_and_private_ones_go() {
        let got = restore(&[
            ("STARFLUX_HOST_LD_LIBRARY_PATH", "/opt/host/lib"),
            ("STARFLUX_HOST_VK_DRIVER_FILES", ""),
            ("STARFLUX_HOST_LIBVA_DRIVERS_PATH", "/usr/lib/dri"),
            ("LIBGL_DRIVERS_PATH", "/nix/store/m/lib/dri"),
        ]);
        assert_eq!(got.len(), PRIVATE.len());
        assert_eq!(got["LD_LIBRARY_PATH"].as_deref(), Some("/opt/host/lib"));
        assert_eq!(got["LIBVA_DRIVERS_PATH"].as_deref(), Some("/usr/lib/dri"));
        // Unset by the caller (or recorded by an older launcher): removed.
        for key in [
            "LIBGL_DRIVERS_PATH",
            "VK_DRIVER_FILES",
            "__EGL_VENDOR_LIBRARY_FILENAMES",
        ] {
            assert_eq!(got[key], None, "{key}");
        }
    }

    #[test]
    fn host_commands_are_configured_without_spawning() {
        let command = command("python3");
        let configured: Vec<_> = command.get_envs().collect();
        if std::env::var_os(ORIGINAL).is_none() {
            assert!(configured.is_empty());
        } else {
            assert!(
                configured
                    .iter()
                    .any(|(key, _)| *key == "LIBGL_DRIVERS_PATH")
            );
        }
    }
}

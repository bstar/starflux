//! Playtronics runs STAR/FOLD through the termfilechooser adapter. Every
//! native window gets a private reply directory for its current request.
use anyhow::{Context, Result, ensure};
use gio::glib;
use std::{
    env,
    fs::Permissions,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::Arc,
    task::Poll,
};

/// Respect the desktop's STAR/FOLD override as well as the system adapter.
/// A picker command is an absolute executable, never a shell fragment.
fn configured(config: &Path) -> Option<PathBuf> {
    let key = glib::KeyFile::new();
    key.load_from_file(config, glib::KeyFileFlags::NONE).ok()?;
    let cmd = PathBuf::from(key.string("filechooser", "cmd").ok()?.as_str());
    let name = cmd.file_name()?.to_str()?;
    (cmd.is_absolute()
        && (matches!(name, "playtronics-picker" | "fold-picker") || name.ends_with("-fold-picker")))
    .then_some(cmd)
}

pub fn desktop() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR").filter(|p| Path::new(p).is_absolute())?;
    env::var_os("WAYLAND_DISPLAY").filter(|s| !s.is_empty())?;
    let config = glib::user_config_dir().join("xdg-desktop-portal-termfilechooser/config");
    let system = PathBuf::from("/run/current-system/sw/bin/playtronics-picker");
    configured(&config)
        .into_iter()
        .chain([system])
        .find(|p| p.is_file())
}

#[derive(Clone, Copy)]
pub enum Kind {
    Plan,
    Directory,
}

#[derive(Clone)]
pub struct Picker(Arc<Request>);

struct Request {
    scratch: tempfile::TempDir,
    child: Child,
}

impl Picker {
    pub fn start(program: &Path, folder: &Path, kind: Kind) -> Result<Self> {
        let runtime = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .context("Missing desktop runtime directory")?;
        let (prefix, directory) = match kind {
            Kind::Plan => ("starflux-plan-", "0"),
            Kind::Directory => ("starflux-folder-", "1"),
        };
        let scratch = tempfile::Builder::new()
            .prefix(prefix)
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(runtime)?;
        let child = crate::host_env::command(program)
            .args(["0", directory, "0"]) // multiple, directory, save
            .arg(folder)
            .arg(scratch.path().join("selection"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .context("Could not open STAR/FOLD")?;
        Ok(Self(Arc::new(Request { scratch, child })))
    }

    /// Only the live page polls the child. A stale/cloned prompt can never
    /// deliver a file to a different page, project or window.
    pub fn poll(&mut self) -> Poll<Result<Option<PathBuf>>> {
        let Some(req) = Arc::get_mut(&mut self.0) else {
            return Poll::Pending;
        };
        let Some(status) = req.child.try_wait()? else {
            return Poll::Pending;
        };
        if !status.success() {
            return Poll::Ready(Err(anyhow::anyhow!("Could not open STAR/FOLD")));
        }
        let bytes = crate::runtime::read_regular_file(&req.scratch.path().join("selection"), 4096)?
            .context("STAR/FOLD closed without returning a result")?;
        Poll::Ready(selection(&bytes))
    }
}

pub(crate) fn selection(reply: &[u8]) -> Result<Option<PathBuf>> {
    if reply.is_empty() {
        return Ok(None);
    }
    let text = std::str::from_utf8(reply).context("Use a UTF-8 path")?;
    let value = text.strip_suffix('\n').unwrap_or(text);
    ensure!(
        Path::new(value).is_absolute() && !value.contains(['\r', '\n', '\0']),
        "STAR/FOLD must return one absolute path"
    );
    Ok(Some(value.into()))
}

impl Drop for Request {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // The helper also owns a viewer and sometimes a relay. Terminate
            // our private group before reaping its leader, so its ID is live.
            let group = -(self.child.id() as i32);
            unsafe { libc::kill(group, libc::SIGTERM) };
            // Give the adapter a chance to clean up, without letting a stuck
            // viewer keep the window waiting on cancellation.
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(4));
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
            }
            unsafe { libc::kill(group, libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn uses_the_configured_playtronics_adapter_without_shell_parsing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("config");
        for cmd in [
            "/run/current-system/sw/bin/playtronics-picker",
            "/nix/store/abc-fold-picker",
            "/home/Example User/.local/libexec/starfold-picker/fold-picker",
        ] {
            fs::write(&config, format!("[filechooser]\ncmd={cmd}\n"))?;
            assert_eq!(configured(&config).as_deref(), Some(Path::new(cmd)));
        }
        for cmd in [
            "fold-picker",
            "./playtronics-picker",
            "/usr/bin/other",
            "/bin/sh -c /fold-picker --run",
        ] {
            fs::write(&config, format!("[filechooser]\ncmd={cmd}\n"))?;
            assert!(configured(&config).is_none());
        }
        Ok(())
    }

    #[test]
    fn handles_folder_names_verbatim_and_rejects_ambiguous_results() -> Result<()> {
        let name = "/home/Example User/Project Ω  ";
        assert_eq!(
            selection(format!("{name}\n").as_bytes())?.as_deref(),
            Some(Path::new(name))
        );
        assert!(selection(b"")?.is_none());
        for invalid in [
            b"../demo".as_slice(),
            b"\n",
            b"/one\n/two\n",
            b"/foo\0",
            b"/\xff",
            b"/foo\r\n",
        ] {
            assert!(selection(invalid).is_err());
        }
        Ok(())
    }
}

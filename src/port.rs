//! STAR/PORT owns pairing and transport. FLUX only attaches to a locally
//! approved, one-use stream. Never turn an endpoint into a host command.
use anyhow::{Context, Result, ensure};
use starcore::terminal_graphics::session;
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
};
pub fn valid(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn runtime() -> Result<PathBuf> {
    let dir =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").context("Missing XDG_RUNTIME_DIR")?);
    let m = dir.symlink_metadata()?;
    ensure!(
        dir.is_absolute()
            && m.is_dir()
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o077 == 0,
        "Expected a private runtime directory"
    );
    Ok(dir)
}
pub fn socket(id: &str) -> Result<PathBuf> {
    ensure!(valid(id), "Expected a STAR/PORT endpoint ID");
    let path = runtime()?.join(format!("sp-flux-{id}"));
    let m = path
        .symlink_metadata()
        .context("No approved STAR/PORT attachment. Request a new grant on the host")?;
    ensure!(
        m.file_type().is_socket() && m.uid() == unsafe { libc::geteuid() },
        "Invalid STAR/PORT socket"
    );
    Ok(path)
}
pub fn ready() -> Vec<String> {
    let mut ids: Vec<_> = runtime()
        .and_then(|r| Ok(fs::read_dir(r)?))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_prefix("sp-flux-")?;
            socket(id).ok().map(|_| id.to_owned())
        })
        .collect();
    ids.sort();
    ids
}
/// Ordinary graphical frontends exit on detach. Use the durable controller
/// instead so a network change never takes over an open local window.
pub fn share(workspace: &str, ip: &str) -> Result<()> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let addr: std::net::Ipv4Addr = ip.parse()?;
    ensure!(
        addr.is_loopback() || addr.is_private(),
        "Choose a private interface"
    );
    let root = crate::root()?;
    let path = session::socket_path(&root, workspace)?;
    let config = crate::saved(workspace)?;
    ensure!(
        config.workspace == workspace && config.host.is_none(),
        "Expected a local workspace"
    );
    {
        let _guard = crate::project_sync::Transaction::acquire(
            root.join(format!("{workspace}.start.lock")),
        )?;
        if !crate::socket_active(&path)? {
            let mut child = Command::new(std::env::current_exe()?)
                .args(["--serve", workspace])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(
                    fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(root.join(format!("{workspace}.log")))?,
                )
                .process_group(0)
                .spawn()?;
            let started = Instant::now();
            while !crate::socket_active(&path)? {
                ensure!(
                    child.try_wait()?.is_none(),
                    "Controller exited before attachment"
                );
                if started.elapsed() > Duration::from_secs(20) {
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!("Controller startup timed out")
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    eprintln!(
        "Offering {workspace} gives an approved peer interactive account access. Type revoke to disconnect."
    );
    Err(std::process::Command::new("starportd")
        .args(["flux-host", ip])
        .arg(path)
        .exec())
    .context("Start STAR/PORT service")
}
#[cfg(test)]
mod tests {
    #[test]
    fn endpoints_are_not_hosts_or_paths() {
        assert!(super::valid(&"a4".repeat(32)));
        for id in [
            "localhost",
            "../etc",
            "-oProxyCommand",
            "peer",
            &"B".repeat(64),
        ] {
            assert!(!super::valid(id))
        }
    }
}

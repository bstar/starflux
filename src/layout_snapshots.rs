//! Rolling copies of the saved layout: sessions, projects, their tabs and
//! splits, window layouts and saved conversations. One is taken at most every
//! fifteen minutes while the layout changes, and one when a shutdown is
//! announced; the newest [`KEEP`] are kept. Terminals and screens are not part
//! of a layout.
use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const KEEP: usize = 48;
const EVERY: Duration = Duration::from_secs(15 * 60);
/// Bounds for one saved file, one snapshot's files, and a snapshot on disk.
const FILE: usize = 4 * 1024 * 1024;
const TOTAL: usize = 64 * 1024 * 1024;
const FILES: usize = 4096;
const SUFFIX: &str = ".json.gz";

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Snapshot {
    version: u8,
    at_ms: u64,
    reason: String,
    /// Paths relative to the STAR/FLUX data directory, and their text.
    files: BTreeMap<String, String>,
}

fn data() -> Result<PathBuf> {
    crate::project_state::data_root()?
        .parent()
        .map(Path::to_owned)
        .context("No STAR/FLUX data directory")
}
fn directory(data: &Path) -> Result<PathBuf> {
    let path = data.join("layouts");
    starcore::terminal_graphics::session::private_root(&path)?;
    Ok(path)
}

/// Whether a file is part of the layout: what a project is, its tabs and
/// splits, its window layouts and saved conversations, and the sessions.
fn layout_file(folder: &str, name: &str) -> bool {
    let plain = !name.starts_with('.')
        && !name.ends_with(".lock")
        && !name.contains(".bak")
        && !name.contains(".tmp");
    plain
        && match folder {
            "projects" => {
                name.ends_with(".json")
                    && ["navigation", "snapshot", "attention-query"]
                        .iter()
                        .all(|kind| !name.ends_with(&format!(".{kind}.json")))
            }
            "sessions" => true,
            _ => false,
        }
}

fn collect(data: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let mut total = 0;
    for folder in ["projects", "sessions"] {
        let entries = match fs::read_dir(data.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !entry.file_type()?.is_file() || !layout_file(folder, &name) {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            if text.len() > FILE {
                continue;
            }
            total += text.len();
            ensure!(
                total <= TOTAL && files.len() < FILES,
                "The layout is too large to snapshot"
            );
            files.insert(format!("{folder}/{name}"), text);
        }
    }
    Ok(files)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Saved snapshots, newest first, by the time in their names.
fn saved(directory: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let Some(at) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(SUFFIX))
            .and_then(|stem| stem.split_once('-'))
            .and_then(|(at, _)| at.parse::<u64>().ok())
        else {
            continue;
        };
        found.push((at, path));
    }
    found.sort_by(|a, b| b.cmp(a));
    Ok(found)
}

fn read(path: &Path) -> Result<Snapshot> {
    let mut text = Vec::new();
    GzDecoder::new(fs::File::open(path)?)
        .take(TOTAL as u64 * 2)
        .read_to_end(&mut text)?;
    let snapshot: Snapshot = serde_json::from_slice(&text)?;
    ensure!(snapshot.version == 1, "Unknown layout snapshot version");
    for (path, text) in &snapshot.files {
        let (folder, name) = path.split_once('/').context("Invalid layout path")?;
        ensure!(
            layout_file(folder, name) && !name.contains('/') && name != ".." && text.len() <= FILE,
            "Invalid layout file {}",
            path.escape_debug()
        );
    }
    Ok(snapshot)
}

/// Take a snapshot unless the layout is unchanged since the newest one.
/// Returns its name.
pub fn take(reason: &str) -> Result<Option<String>> {
    take_in(&data()?, reason)
}
fn take_in(data: &Path, reason: &str) -> Result<Option<String>> {
    ensure!(
        !reason.is_empty() && reason.bytes().all(|b| b.is_ascii_lowercase()),
        "Invalid snapshot reason"
    );
    let directory = directory(data)?;
    let files = collect(data)?;
    let existing = saved(&directory)?;
    if files.is_empty()
        || existing
            .first()
            .and_then(|(_, path)| read(path).ok())
            .is_some_and(|newest| newest.files == files)
    {
        return Ok(None);
    }
    let at = now_ms().max(existing.first().map_or(0, |(at, _)| at + 1));
    let name = format!("{at}-{reason}");
    let snapshot = Snapshot {
        version: 1,
        at_ms: at,
        reason: reason.into(),
        files,
    };
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    serde_json::to_writer(&mut encoder, &snapshot)?;
    starcore::fs::write_private(
        &directory.join(format!("{name}{SUFFIX}")),
        &encoder.finish()?,
    )?;
    for (_, old) in saved(&directory)?.into_iter().skip(KEEP) {
        let _ = fs::remove_file(old);
    }
    Ok(Some(name))
}

/// Take a periodic snapshot when the newest is older than fifteen minutes.
/// Failures never stop the save that prompted it.
pub fn take_if_due() {
    let due = data().and_then(|data| directory(&data)).and_then(|dir| {
        Ok(saved(&dir)?
            .first()
            .is_none_or(|(at, _)| now_ms().saturating_sub(*at) >= EVERY.as_millis() as u64))
    });
    if due.unwrap_or(false)
        && let Err(error) = take("periodic")
    {
        tracing::warn!("Could not snapshot the layout: {error:#}");
    }
}

/// The saved snapshots, newest first: name, time, reason, project count.
pub fn list() -> Result<Vec<serde_json::Value>> {
    let directory = directory(&data()?)?;
    let mut listed = Vec::new();
    for (at, path) in saved(&directory)? {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(SUFFIX))
            .unwrap_or_default()
            .to_owned();
        match read(&path) {
            Ok(snapshot) => listed.push(serde_json::json!({
                "name": name,
                "at_ms": at,
                "reason": snapshot.reason,
                "projects": snapshot.files.keys().filter(|path| path.ends_with(".model.json")).count(),
                "files": snapshot.files.len(),
            })),
            Err(error) => listed.push(serde_json::json!({
                "name": name,
                "at_ms": at,
                "error": format!("{error:#}"),
            })),
        }
    }
    Ok(listed)
}

/// Put a snapshot's layout back. Every window must be closed first; the
/// current layout is snapshotted beforehand, so a restore can be undone.
/// Files the snapshot does not have are left alone. Returns the name of the
/// snapshot of the layout it replaced, if one was taken.
pub fn restore(name: &str) -> Result<Option<String>> {
    let open = crate::frontend_commands::list(None)?;
    if open["frontends"].as_array().is_some_and(|f| !f.is_empty()) {
        bail!("Close every STAR/FLUX window before restoring a layout");
    }
    restore_in(&data()?, name)
}
fn restore_in(data: &Path, name: &str) -> Result<Option<String>> {
    ensure!(
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Invalid layout snapshot name"
    );
    let path = directory(data)?.join(format!("{name}{SUFFIX}"));
    let snapshot = read(&path).with_context(|| format!("Layout snapshot {name}"))?;
    let before = take_in(data, "restore")?;
    for (file, text) in &snapshot.files {
        let target = data.join(file);
        if let Some(parent) = target.parent() {
            starcore::terminal_graphics::session::private_root(parent)?;
        }
        starcore::fs::write_private(&target, text.as_bytes())?;
    }
    Ok(before)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshots_roll_skip_unchanged_layouts_and_restore() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("starflux");
        for folder in ["projects", "sessions"] {
            starcore::terminal_graphics::session::private_root(&data.join(folder)).unwrap();
        }
        let write = |path: &str, text: &str| fs::write(data.join(path), text).unwrap();
        write("projects/a.json", "{\"workspace\":\"a\"}");
        write("projects/a.model.json", "{\"terminals\":[0]}");
        write("projects/a.model.lock", "");
        write("projects/c.navigation.json", "{}");
        write("projects/c.json.bak-old", "{}");
        write("sessions/default.json", "{\"id\":\"default\"}");
        let first = take_in(&data, "periodic").unwrap().unwrap();
        let taken = read(&directory(&data).unwrap().join(format!("{first}{SUFFIX}"))).unwrap();
        assert_eq!(
            taken.files.keys().collect::<Vec<_>>(),
            [
                "projects/a.json",
                "projects/a.model.json",
                "sessions/default.json"
            ]
        );
        assert_eq!(take_in(&data, "periodic").unwrap(), None);
        write("projects/a.model.json", "{\"terminals\":[0,1]}");
        let second = take_in(&data, "shutdown").unwrap().unwrap();
        assert_ne!(first, second);
        write("projects/a.model.json", "{\"terminals\":[2]}");
        let before = restore_in(&data, &first).unwrap().unwrap();
        assert_eq!(
            fs::read_to_string(data.join("projects/a.model.json")).unwrap(),
            "{\"terminals\":[0]}"
        );
        // The replaced layout was kept, so the restore can be undone.
        restore_in(&data, &before).unwrap();
        assert_eq!(
            fs::read_to_string(data.join("projects/a.model.json")).unwrap(),
            "{\"terminals\":[2]}"
        );
        assert!(restore_in(&data, "../x").is_err());
        assert!(restore_in(&data, "1-missing").is_err());
        for _ in 0..KEEP + 3 {
            write("sessions/default.json", &uuid::Uuid::new_v4().to_string());
            take_in(&data, "periodic").unwrap().unwrap();
        }
        assert_eq!(saved(&directory(&data).unwrap()).unwrap().len(), KEEP);
    }
    #[test]
    fn snapshots_hold_only_layout_files() {
        let mut snapshot = Snapshot {
            version: 1,
            at_ms: 1,
            reason: "periodic".into(),
            files: BTreeMap::from([("projects/../../x.json".into(), String::new())]),
        };
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("1-periodic.json.gz");
        let save = |snapshot: &Snapshot| {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            serde_json::to_writer(&mut encoder, snapshot).unwrap();
            fs::write(&path, encoder.finish().unwrap()).unwrap();
        };
        save(&snapshot);
        assert!(read(&path).is_err());
        snapshot.files = BTreeMap::from([("native-sources/owner.json".into(), String::new())]);
        save(&snapshot);
        assert!(read(&path).is_err());
        snapshot.files = BTreeMap::from([("projects/a.model.json".into(), String::new())]);
        save(&snapshot);
        assert!(read(&path).is_ok());
    }
}

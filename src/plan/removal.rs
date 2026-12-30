//! Destructive edits are available only from the interactive confirmation.
//! Git is advisory. A new file or local edits may have no committed copy.
use super::*;
use super::{
    documents::{self, Library},
    organizer::{Item, Key, Stamp},
};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, OpenOptionsExt},
    },
    process::Stdio,
    time::{Duration, Instant},
};

#[derive(Clone, Hash)]
pub struct Source {
    pub file: String,
    pub git: String,
    stamp: Stamp,
    digest: [u8; 32],
}

#[derive(Clone, Hash)]
pub struct Removal {
    pub saved: Vec<(Id, String)>,
    pub files: Vec<Source>,
    pub recovery: PathBuf,
    pub keep_files: bool,
    pub can_keep: bool,
    revision: u64,
}

/// Ask Git about a path relative to its own parent, so nested repositories
/// and worktrees work. Compare raw bytes, ignoring filters and timestamps.
/// No hooks, checkout, staging, fetch, or write to the index.
fn git_copy(path: &Path, bytes: &[u8], deadline: Instant) -> Option<String> {
    use gio::glib::{ChecksumType, compute_checksum_for_data};
    if Instant::now() >= deadline {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let mut child = crate::host_env::command("git")
        .args([
            "--no-optional-locks",
            "--no-lazy-fetch",
            "--no-replace-objects",
            "-C",
        ])
        .arg(path.parent()?)
        .args(["cat-file", "--batch-check"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut input) = child.stdin.take() {
        let _ = writeln!(input, "HEAD\nHEAD:./{name}\n:./{name}");
    }
    // The three batch-check lines fit in a pipe. Bound the total wait across
    // the entire selection, including repositories on slow mounts.
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    let mut lines = text.lines();
    let mut head = lines.next()?.split_whitespace();
    let commit = head.next()?;
    if head.next()? != "commit"
        || !matches!(commit.len(), 40 | 64)
        || !commit.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let mut blob = lines.next()?.split_whitespace();
    let oid = blob.next()?;
    if blob.next()? != "blob" {
        return Some("No copy at HEAD".into());
    }
    let mut raw = format!("blob {}\0", bytes.len()).into_bytes();
    raw.extend_from_slice(bytes);
    let kind = if oid.len() == 40 {
        ChecksumType::Sha1
    } else {
        ChecksumType::Sha256
    };
    if compute_checksum_for_data(kind, &raw)?.as_str() != oid {
        return Some("Local contents differ from HEAD".into());
    }
    let index = lines.next()?.split_whitespace().next()?;
    let staged = if index != oid {
        " · index differs"
    } else {
        ""
    };
    Some(format!("Matches Git {}{staged}", &commit[..10]))
}

fn source_bytes(path: &Path, stamp: Stamp) -> Result<Vec<u8>> {
    let m = path.symlink_metadata()?;
    ensure!(
        m.is_file() && Stamp::from(&m) == stamp,
        "File changed since selection"
    );
    let bytes = read_file(path, documents::MAX_DOCUMENT)?.context("Missing file")?;
    // File contents must pass the same text checks as an import.
    documents::Document::new(std::str::from_utf8(&bytes)?, "File", None)?;
    Ok(bytes)
}

impl Removal {
    pub fn prepare(config: &Config, library: &Library, targets: &[&Item]) -> Result<Self> {
        let root = folders::root(config).context("Open a project folder first")?;
        let recovery = Plan::path(config)?
            .with_extension("recovery")
            .join(uuid::Uuid::new_v4().to_string());
        Self::review(&root, library, targets, recovery)
    }

    fn review(
        root: &Path,
        library: &Library,
        targets: &[&Item],
        recovery: PathBuf,
    ) -> Result<Self> {
        ensure!(!targets.is_empty(), "Select plans first");
        let mut saved = Vec::new();
        let mut files = Vec::new();
        let mut can_keep = true;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut seen = BTreeSet::new();
        for item in targets {
            if let Key::Saved(id) = item.key {
                let e = library.get(id)?;
                ensure!(
                    e.author.is_none() && e.file() == item.file.as_deref(),
                    "Review the proposal before deleting"
                );
                saved.push((id, e.title().to_owned()));
            } else {
                ensure!(
                    matches!(&item.key,Key::File(f) if Some(f)==item.file.as_ref() && library.linked(f).is_none() && (organizer::likely(f) || library.files.contains_key(f))),
                    "Invalid file selection"
                );
                can_keep = false;
            }
            let Some(file) = &item.file else { continue };
            if item.stamp.is_none() && matches!(item.key, Key::Saved(_)) {
                // An unavailable source is never a deletion target.
                continue;
            }
            if !seen.insert(file) {
                continue;
            }
            ensure!(
                plain(file, 512)
                    && relative(file)
                    && file
                        .split('/')
                        .all(|part| !part.is_empty() && !part.starts_with('.'))
                    && documents::supported(Path::new(file)),
                "Choose a regular plan file"
            );
            let stamp = item.stamp.context("File unavailable")?;
            ensure!(
                organizer::file_stamp(root, file) == Some(stamp),
                "{file} changed. Refresh the organizer"
            );
            let path = root.join(file);
            let bytes =
                source_bytes(&path, stamp).with_context(|| format!("Cannot delete {file}"))?;
            let git =
                git_copy(&path, &bytes, deadline).unwrap_or_else(|| "No verified Git copy".into());
            files.push(Source {
                file: file.clone(),
                git,
                stamp,
                digest: Sha256::digest(&bytes).into(),
            });
        }
        // An older library can contain two snapshots with the same source.
        ensure!(
            files.iter().all(|f| library
                .entries
                .iter()
                .filter(|e| e.file() == Some(&f.file))
                .all(|e| saved.iter().any(|(id, _)| *id == e.id))),
            "Another saved plan uses this file. Select both in Organize"
        );
        Ok(Self {
            saved,
            files,
            recovery,
            can_keep,
            keep_files: false,
            revision: library.revision,
        })
    }

    pub fn apply(&self, config: &Config) -> Result<Library> {
        let _lock = crate::project_sync::transaction(config)?;
        folders::require_owner(config)?;
        let root = folders::root(config).context("Folder unavailable")?;
        let mut library = Library::load(config)?;
        ensure!(
            library.revision == self.revision,
            "Plans changed in another session. Go back and refresh"
        );
        ensure!(
            self.recovery.parent()
                == Some(Plan::path(config)?.with_extension("recovery").as_path()),
            "Folder changed"
        );
        self.apply_in(&root, &mut library, |l| l.commit(config))?;
        Ok(library)
    }

    fn apply_in(
        &self,
        root: &Path,
        library: &mut Library,
        save: impl FnOnce(&mut Library) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !self.keep_files || self.can_keep,
            "Select a saved plan to keep the original"
        );
        let files = if self.keep_files {
            &[][..]
        } else {
            self.files.as_slice()
        };
        let mut pending = Vec::new();
        for source in files {
            let path = BoundPath::new(root, &source.file)?;
            source.read(&path.original)?;
            pending.push((source, path));
        }
        let parent = self.recovery.parent().context("Missing recovery folder")?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        ensure!(
            !parent.symlink_metadata()?.is_symlink(),
            "Choose a local recovery folder"
        );
        fs::DirBuilder::new().mode(0o700).create(&self.recovery)?;
        let mut updated = library.clone();
        for (id, _) in &self.saved {
            let entry = library.get(*id)?;
            ensure!(entry.author.is_none(), "Resolve the proposal first");
            let doc = entry.current.as_ref().context("Missing saved plan")?;
            starcore::fs::write_private(
                &self.recovery.join(format!("plan-{id}.md")),
                doc.markdown.as_bytes(),
            )?;
            // Preserve filing information and any approved analysis as well
            // as the immediately readable Markdown copy.
            starcore::fs::write_private(
                &self.recovery.join(format!("plan-{id}.json")),
                &serde_json::to_vec_pretty(entry)?,
            )?;
            updated.discard(*id, true)?;
        }
        for (source, path) in &pending {
            let bytes = source.read(&path.original)?;
            starcore::fs::write_private(&self.recovery.join("files").join(&source.file), &bytes)?;
            updated.files.remove(&source.file);
        }
        // Every backup must be written successfully before the first move.
        // A concurrent edit, failed move or library write rolls back the batch.
        for (source, path) in &mut pending {
            path.stage()?;
            source.read(&path.temporary)?;
        }
        save(&mut updated)?;
        *library = updated;
        for (_, path) in &mut pending {
            path.staged = false;
        }
        for (_, path) in &pending {
            fs::remove_file(&path.temporary).with_context(|| {
                format!(
                    "Removed plans. Temporary file remains at {}",
                    path.temporary.display()
                )
            })?;
        }
        Ok(())
    }
}

impl Source {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        let bytes = source_bytes(path, self.stamp)
            .with_context(|| format!("{} changed. Review again", self.file))?;
        ensure!(
            <[u8; 32]>::from(Sha256::digest(&bytes)) == self.digest,
            "{} changed. Review again",
            self.file
        );
        Ok(bytes)
    }
}

// Hold the parent directory open throughout the confirmation transaction.
// A replaced ancestor or symlink cannot redirect operations to another tree.
struct BoundPath {
    _directory: fs::File,
    original: PathBuf,
    temporary: PathBuf,
    staged: bool,
}

impl BoundPath {
    fn new(root: &Path, file: &str) -> Result<Self> {
        ensure!(
            root.canonicalize()? == root && relative(file),
            "Folder changed"
        );
        let directory = |path: &Path| {
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
                .open(path)
        };
        let fd_path = |d: &fs::File| PathBuf::from(format!("/proc/self/fd/{}", d.as_raw_fd()));
        let mut d = directory(root)?;
        let file = Path::new(file);
        for component in file.parent().context("Missing directory")? {
            d = directory(&fd_path(&d).join(component))?;
        }
        let base = fd_path(&d);
        let original = base.join(file.file_name().context("Missing filename")?);
        let temporary = base.join(format!(".starflux-{}", uuid::Uuid::new_v4()));
        Ok(Self {
            _directory: d,
            original,
            temporary,
            staged: false,
        })
    }

    fn stage(&mut self) -> Result<()> {
        rename(&self.original, &self.temporary)?;
        self.staged = true;
        Ok(())
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both NUL-terminated paths live through the syscall. Never
    // overwrite a new file if an external writer races with rollback.
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

impl Drop for BoundPath {
    fn drop(&mut self) {
        if self.staged
            && let Err(e) = rename(&self.temporary, &self.original)
        {
            tracing::error!(error=%e, file=%self.temporary.display(), "file changed during plan deletion rollback");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::organizer::Organizer;
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        process::Command,
    };

    #[test]
    fn verifies_git_content_in_nested_repo_without_staging() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let repo = temp.path().join("quoted ' folder");
        fs::create_dir(&repo)?;
        let path = repo.join("roadmap Ω.md");
        let check = |bytes: &[u8]| git_copy(&path, bytes, Instant::now() + Duration::from_secs(3));
        fs::write(&path, "# Working")?;
        for args in [
            vec!["init", "-q"],
            vec!["add", "--", "roadmap Ω.md"],
            vec![
                "-c",
                "user.name=Test",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "Sample",
            ],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&repo)
                    .args(args)
                    .env("HOME", temp.path())
                    .status()?
                    .success()
            );
        }
        assert!(check(b"# Working").unwrap().starts_with("Matches Git"));
        assert!(check(b"# Different").unwrap().contains("differ"));
        let original = fs::read(repo.join(".git/index"))?;
        let mut library = Library::default();
        let org = Organizer::collect(
            temp.path(),
            &library,
            vec!["quoted ' folder/roadmap Ω.md".into()],
            0,
        );
        let review = Removal::review(
            temp.path(),
            &library,
            &org.targets(0)?,
            temp.path().join("recovery"),
        )?;
        review.apply_in(temp.path(), &mut library, |_| Ok(()))?;
        assert!(!path.exists());
        assert_eq!(original, fs::read(repo.join(".git/index"))?);
        Ok(())
    }

    #[test]
    fn stale_files_and_failed_writes_leave_every_original_in_place() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut library = Library::default();
        let files = vec![String::from("PLAN.md"), String::from("roadmap.md")];
        for file in &files {
            fs::write(root.join(file), file)?;
        }
        let mut org = Organizer::collect(root, &library, files.clone(), 0);
        org.marked = org.visible().map(|i| i.key.clone()).collect();
        let review = Removal::review(root, &library, &org.targets(0)?, root.join("backup"))?;
        assert!(
            review
                .apply_in(root, &mut library, |_| anyhow::bail!("write failed"))
                .is_err()
        );
        for name in &files {
            assert_eq!(fs::read_to_string(root.join(name))?, *name);
            assert_eq!(
                fs::read_to_string(root.join("backup/files").join(name))?,
                *name
            );
        }
        fs::write(root.join("roadmap.md"), "A newer version")?;
        let mut newer = review.clone();
        newer.recovery = root.join("newer");
        assert!(newer.apply_in(root, &mut library, |_| Ok(())).is_err());
        assert_eq!(fs::read_to_string(root.join("PLAN.md"))?, "PLAN.md");
        assert_eq!(
            fs::read_to_string(root.join("roadmap.md"))?,
            "A newer version"
        );
        assert!(!newer.recovery.exists());
        fs::remove_file(root.join("roadmap.md"))?;
        symlink("PLAN.md", root.join("roadmap.md"))?;
        assert!(newer.apply_in(root, &mut library, |_| Ok(())).is_err());
        assert!(root.join("roadmap.md").is_symlink());
        assert_eq!(fs::read_to_string(root.join("PLAN.md"))?, "PLAN.md");
        Ok(())
    }

    #[test]
    fn recovery_keeps_original_bytes_and_saved_snapshot_separately() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut library = Library::default();
        let bytes = b"# Uncommitted\r\n";
        fs::write(root.join("PLAN.md"), bytes)?;
        library.import(documents::Document::new("# Old", "PLAN.md", None)?)?;
        let org = Organizer::collect(root, &library, vec![], 0);
        let review = Removal::review(root, &library, &org.targets(0)?, root.join("backup"))?;
        let mut keep = review.clone();
        keep.keep_files = true;
        keep.recovery = root.join("other");
        let mut copy = library.clone();
        keep.apply_in(root, &mut copy, |_| Ok(()))?;
        assert!(copy.entries.is_empty());
        assert_eq!(fs::read(root.join("PLAN.md"))?, bytes);
        review.apply_in(root, &mut library, |_| Ok(()))?;
        assert!(!root.join("PLAN.md").exists());
        assert!(library.entries.is_empty());
        let file = root.join("backup/files/PLAN.md");
        assert_eq!(fs::read(&file)?, bytes);
        assert_eq!(fs::metadata(file)?.permissions().mode() & 0o077, 0);
        assert_eq!(fs::read_to_string(root.join("backup/plan-1.md"))?, "# Old");
        let entry: documents::Entry =
            serde_json::from_slice(&fs::read(root.join("backup/plan-1.json"))?)?;
        assert_eq!(entry.current.unwrap().source, "PLAN.md");
        Ok(())
    }
}

//! Turn a single STAR/FOLD selection into a reviewable plan snapshot.
use super::documents::{Document, picked_document};
use crate::fold_picker::{self, Kind};
use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    task::{Poll, ready},
};

#[derive(Clone)]
pub struct Picker {
    folder: PathBuf,
    request: fold_picker::Picker,
}

impl Picker {
    pub fn start(program: &Path, folder: PathBuf) -> Result<Self> {
        let request = fold_picker::Picker::start(program, &folder, Kind::Plan)?;
        Ok(Self { folder, request })
    }

    pub fn poll(&mut self) -> Poll<Result<Option<Document>>> {
        let path = ready!(self.request.poll())?;
        Poll::Ready(path.map(|p| picked_document(&self.folder, &p)).transpose())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::documents::{Library, MAX_DOCUMENT};
    use std::{fs, os::unix::fs::symlink};

    fn selection(root: &Path, reply: &[u8]) -> Result<Option<Document>> {
        fold_picker::selection(reply)?
            .map(|p| picked_document(root, &p))
            .transpose()
    }

    #[test]
    fn only_project_selections_are_linked_even_with_identical_names() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("Project");
        let other = temp.path().canonicalize()?.join("Project archive");
        fs::create_dir(&root)?;
        fs::create_dir(&other)?;
        let name = "Plan 'Ω' and $notes.MD";
        let local = root.join(name);
        let external = other.join(name);
        fs::write(&local, "# Inside")?;
        fs::write(&external, "# Outside\r\n- [ ] Example")?;
        let select = |p: &Path| selection(&root, format!("{}\n", p.display()).as_bytes());
        let mut library = Library::default();
        let first = library.import(select(&local)?.unwrap())?;
        let snapshot = select(&external)?.unwrap();
        fs::write(&external, "# Updated after preview")?;
        assert!(!snapshot.source.contains("archive"));
        assert!(snapshot.source.contains(name));
        assert_eq!(snapshot.markdown, "# Outside\n- [ ] Example");
        let second = library.import(snapshot)?;
        let saved: Library = serde_json::from_slice(&serde_json::to_vec(&library)?)?;
        assert_eq!(saved.get(first)?.file(), Some(name));
        assert_eq!(saved.get(second)?.file(), None);
        assert_eq!(saved.linked(name).unwrap().id, first);
        assert!(super::super::documents::read_document(&root, external.to_str().unwrap()).is_err());
        Ok(())
    }

    #[test]
    fn cancelled_invalid_or_ambiguous_reply_never_opens_a_document() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let root = dir.join("Root");
        fs::create_dir(&root)?;
        let valid = dir.join("valid.txt");
        fs::write(&valid, "Hello")?;
        fs::write(dir.join("other.sh"), "Contents")?;
        fs::write(dir.join("binary.md"), [0xff, 0xfe])?;
        fs::write(dir.join("large.md"), vec![b'a'; MAX_DOCUMENT + 1])?;
        fs::create_dir(dir.join("dir.txt"))?;
        symlink(&valid, dir.join("alias.md"))?;
        symlink(&dir, dir.join("link"))?;
        assert!(selection(&root, b"")?.is_none());
        for reply in [b"relative.md".as_slice(), b"\xff", b"\n", b"/plan.md\0"] {
            assert!(selection(&root, reply).is_err());
        }
        for file in [
            "alias.md",
            "link/valid.txt",
            "dir.txt",
            "other.sh",
            "binary.md",
            "large.md",
            "missing.md",
        ] {
            let reply = format!("{}\n", dir.join(file).display());
            assert!(selection(&root, reply.as_bytes()).is_err(), "{file}");
        }
        let multiple = format!("{}\n{}\n", valid.display(), valid.display());
        assert!(selection(&root, multiple.as_bytes()).is_err());
        Ok(())
    }
}

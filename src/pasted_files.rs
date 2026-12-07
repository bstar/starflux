//! Files pasted or dropped on the computer that presents a workspace served
//! from another machine.
//!
//! Without the drop protocol, a terminal turns a dropped file into its path,
//! pasted as text, and a file copied in a file manager pastes the same way. On
//! the presenting computer (a Mac running Kitty, or a Linux window served over
//! SSH) that path means nothing to the workspace host. The frontend recognises
//! a paste made only of local files, reads them, and sends them to the host
//! in bounded notices; the host stages them and delivers them to the pane like
//! a dropped file. A paste whose paths also exist on the host is pasted as
//! the text it was.
//!
//! Notices, in order, one transfer at a time:
//! `paste-files:begin;{json}`, `paste-files:data;ID;INDEX;BASE64` for each
//! chunk of file INDEX, then `paste-files:end;ID`, or `paste-files:failed;ID;MESSAGE`.

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

pub const PREFIX: &str = "paste-files:";
/// Most files one paste delivers.
const MAX_FILES: usize = 64;
/// Most bytes one paste delivers.
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// File bytes in one notice, kept well under the frontend message limit.
const CHUNK: usize = 1024 * 1024;
/// Notices read ahead of the frontend.
const QUEUED: usize = 4;

#[derive(Debug, Serialize, Deserialize)]
pub struct Header {
    pub id: u64,
    /// What the terminal pasted, used as is when the host can read the paths.
    pub text: String,
    /// The host may be this computer, so a paste whose paths it can read is
    /// pasted as text. A frontend that knows its host is another machine
    /// (an SSH host) sends false and the files are always delivered.
    #[serde(default)]
    pub maybe_here: bool,
    /// The paths on the presenting computer.
    pub paths: Vec<String>,
    pub files: Vec<FileHeader>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FileHeader {
    pub name: String,
    pub size: u64,
}

/// The regular files a paste names, when it names nothing else. A terminal
/// pastes a dropped or copied file as its path, shell-quoted or as a
/// `file://` URI, one or several.
pub fn local_paths(text: &str) -> Option<Vec<PathBuf>> {
    let text = text.trim();
    if text.is_empty() || text.len() > 64 * 1024 {
        return None;
    }
    let candidates: Vec<String> = if text.lines().all(|l| l.trim().starts_with("file://")) {
        text.lines()
            .map(|l| file_uri_path(l.trim()))
            .collect::<Option<_>>()?
    } else if is_file(Path::new(text)) {
        // An unquoted path with spaces.
        vec![text.to_owned()]
    } else {
        shell_words::split(text).ok()?
    };
    if candidates.is_empty() || candidates.len() > MAX_FILES {
        return None;
    }
    let paths: Vec<PathBuf> = candidates
        .into_iter()
        .map(|c| match c.strip_prefix("~/") {
            Some(rest) => std::env::home_dir().map(|h| h.join(rest)),
            None => Some(PathBuf::from(c)),
        })
        .collect::<Option<_>>()?;
    paths
        .iter()
        .all(|p| p.is_absolute() && is_file(p))
        .then_some(paths)
}

fn is_file(path: &Path) -> bool {
    path.is_absolute() && std::fs::metadata(path).is_ok_and(|m| m.is_file())
}

fn file_uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    // file:///path or file://localhost/path; other hosts are not local files.
    let path = if rest.starts_with('/') {
        rest
    } else {
        rest.strip_prefix("localhost")?
    };
    percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()
        .map(|p| p.into_owned())
}

// ---- Frontend: read local files and queue them as notices ----

static QUEUE: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static ROOM: Condvar = Condvar::new();
static SENDING: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// The next notice for the host, for the frontend's notices callback.
pub fn notice() -> Option<String> {
    let message = QUEUE.lock().unwrap().pop_front();
    if message.is_some() {
        ROOM.notify_all();
    }
    message
}

fn push(message: String) {
    let mut queue = QUEUE.lock().unwrap();
    while queue.len() >= QUEUED {
        queue = ROOM.wait(queue).unwrap();
    }
    queue.push_back(message);
}

/// Send `paths` to the host. `text` is what was pasted; `temporary` files
/// are removed once read; `maybe_here` as in [`Header`]. Returns the notice to
/// send now: the header goes with the paste itself, so the host routes it
/// before anything typed after it, and only the contents follow as notices.
pub fn send(paths: Vec<PathBuf>, text: String, temporary: bool, maybe_here: bool) -> String {
    if SENDING.swap(true, Ordering::AcqRel) {
        return format!("{PREFIX}busy");
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) ^ (std::process::id() as u64) << 32;
    let done = move |paths: &[PathBuf]| {
        if temporary {
            for path in paths {
                let _ = std::fs::remove_file(path);
            }
        }
        SENDING.store(false, Ordering::Release);
    };
    let begin = header(id, &paths, text, maybe_here).and_then(|header| {
        Ok((
            format!("{PREFIX}begin;{}", serde_json::to_string(&header)?),
            header.files,
        ))
    });
    match begin {
        Ok((begin, files)) => {
            std::thread::spawn(move || {
                if let Err(error) = transfer(id, &paths, &files) {
                    QUEUE.lock().unwrap().clear();
                    push(format!("{PREFIX}failed;{id};{error:#}"));
                }
                done(&paths);
            });
            begin
        }
        Err(error) => {
            done(&paths);
            format!("{PREFIX}failed;{id};{error:#}")
        }
    }
}

fn header(id: u64, paths: &[PathBuf], text: String, maybe_here: bool) -> Result<Header> {
    let mut files = Vec::new();
    let mut total = 0u64;
    for path in paths {
        let size = std::fs::metadata(path)
            .with_context(|| format!("{}", path.display()))?
            .len();
        total = total.saturating_add(size);
        ensure!(total <= MAX_BYTES, "Pasted files are over 1 GiB");
        files.push(FileHeader {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".into()),
            size,
        });
    }
    Ok(Header {
        id,
        text,
        maybe_here,
        paths: paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        files,
    })
}

fn transfer(id: u64, paths: &[PathBuf], files: &[FileHeader]) -> Result<()> {
    let mut buffer = vec![0; CHUNK];
    for (index, (path, file)) in paths.iter().zip(files).enumerate() {
        let mut source =
            std::fs::File::open(path).with_context(|| format!("{}", path.display()))?;
        let mut sent = 0u64;
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            sent += n as u64;
            ensure!(sent <= file.size, "{} changed while it was sent", file.name);
            push(format!(
                "{PREFIX}data;{id};{index};{}",
                base64::engine::general_purpose::STANDARD.encode(&buffer[..n])
            ));
        }
        ensure!(sent == file.size, "{} changed while it was sent", file.name);
    }
    push(format!("{PREFIX}end;{id}"));
    Ok(())
}

/// A copied file or picture on the macOS clipboard, for Ctrl+V: its files, or
/// a picture saved to a private temporary file. `None` leaves Ctrl+V to the
/// pane (text, or nothing this can send).
#[cfg(target_os = "macos")]
pub fn mac_clipboard() -> Option<(Vec<PathBuf>, bool)> {
    let directory = std::env::temp_dir().join(format!("starflux-clipboard-{}", user_name()));
    std::fs::create_dir_all(&directory).ok()?;
    std::fs::set_permissions(
        &directory,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let image = directory.join(format!("clipboard-{stamp}.png"));
    // Files first (a Finder copy also offers its name as text), then a
    // picture when the clipboard holds no text, as screenshots do.
    let script = r#"
ObjC.import("AppKit");
function run(argv) {
  var pb = $.NSPasteboard.generalPasteboard;
  var options = $.NSDictionary.dictionaryWithObjectForKey($.NSNumber.numberWithBool(true), "NSPasteboardURLReadingFileURLsOnlyKey");
  var urls = pb.readObjectsForClassesOptions($.NSArray.arrayWithObject($.NSURL), options);
  if (urls && urls.count > 0) {
    var out = [];
    for (var i = 0; i < urls.count; i++) out.push(urls.objectAtIndex(i).path.js);
    return "files\n" + out.join("\n");
  }
  if (pb.stringForType("public.utf8-plain-text")) return "";
  var data = pb.dataForType("public.png");
  if (!data || data.isNil()) {
    var tiff = pb.dataForType("public.tiff");
    if (!tiff || tiff.isNil()) return "";
    var rep = $.NSBitmapImageRep.imageRepWithData(tiff);
    data = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
  }
  if (!data || data.isNil()) return "";
  return data.writeToFileAtomically(argv[0], true) ? "image" : "";
}
"#;
    let output = run_with_timeout(
        std::process::Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script])
            .arg(&image),
        std::time::Duration::from_secs(2),
    )?;
    let output = String::from_utf8_lossy(&output);
    let mut lines = output.lines();
    match lines.next()? {
        "files" => {
            let paths: Vec<PathBuf> = lines
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .filter(|p| is_file(p))
                .take(MAX_FILES)
                .collect();
            (!paths.is_empty()).then_some((paths, false))
        }
        "image" if is_file(&image) => Some((vec![image], true)),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn user_name() -> String {
    std::env::var("USER").unwrap_or_else(|_| "user".into())
}

#[cfg(target_os = "macos")]
fn run_with_timeout(
    command: &mut std::process::Command,
    timeout: std::time::Duration,
) -> Option<Vec<u8>> {
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        (&mut stdout)
            .take(1024 * 1024)
            .read_to_end(&mut data)
            .ok()
            .map(|_| data)
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let data = reader.join().ok().flatten()?;
    status?.success().then_some(data)
}

// ---- Host: receive a transfer into a private stage ----

pub enum Message {
    Begin(Header),
    Data {
        id: u64,
        index: usize,
        bytes: Vec<u8>,
    },
    End(u64),
    Failed {
        id: u64,
        error: String,
    },
    /// The frontend began reading files; progress follows.
    Sending,
    /// A transfer is already under way on the frontend.
    Busy,
}

pub fn parse(rest: &str) -> Result<Message> {
    let (kind, body) = rest.split_once(';').unwrap_or((rest, ""));
    Ok(match kind {
        "begin" => Message::Begin(serde_json::from_str(body)?),
        "data" => {
            let mut parts = body.splitn(3, ';');
            let id = parts.next().context("Missing id")?.parse()?;
            let index = parts.next().context("Missing index")?.parse()?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(parts.next().context("Missing data")?)?;
            Message::Data { id, index, bytes }
        }
        "end" => Message::End(body.parse()?),
        "failed" => {
            let (id, error) = body.split_once(';').context("Missing error")?;
            Message::Failed {
                id: id.parse()?,
                error: error.to_owned(),
            }
        }
        "sending" => Message::Sending,
        "busy" => Message::Busy,
        _ => bail!("Unknown pasted-file message"),
    })
}

/// Files arriving on the host.
pub struct Incoming {
    pub id: u64,
    stage: tempfile::TempDir,
    files: Vec<(PathBuf, u64, u64)>,
    current: Option<(usize, std::fs::File)>,
}

impl Incoming {
    /// Create the stage and an empty file for each one announced.
    pub fn begin(header: &Header, root: &Path) -> Result<Self> {
        ensure!(
            !header.files.is_empty() && header.files.len() <= MAX_FILES,
            "A paste delivers 1 to {MAX_FILES} files"
        );
        let total = header
            .files
            .iter()
            .try_fold(0u64, |sum, f| sum.checked_add(f.size))
            .context("Pasted files are too large")?;
        ensure!(total <= MAX_BYTES, "Pasted files are over 1 GiB");
        std::fs::create_dir_all(root)?;
        std::fs::set_permissions(root, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        // Delivery copies each file out of its stage, which is removed after.
        // A stage outlives that only when STAR/FLUX stopped mid-transfer.
        let day = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        for entry in std::fs::read_dir(root)?.flatten() {
            if entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < day)
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let stage = tempfile::Builder::new().prefix("paste-").tempdir_in(root)?;
        let mut files = Vec::new();
        for (index, file) in header.files.iter().enumerate() {
            // Each file gets its own folder, so equal names cannot collide.
            let folder = stage.path().join(index.to_string());
            std::fs::create_dir(&folder)?;
            let path = folder.join(safe_name(&file.name));
            std::fs::File::create(&path)?;
            files.push((path, file.size, 0));
        }
        Ok(Self {
            id: header.id,
            stage,
            files,
            current: None,
        })
    }

    pub fn data(&mut self, index: usize, bytes: &[u8]) -> Result<()> {
        let (path, size, written) = self.files.get_mut(index).context("Unknown pasted file")?;
        ensure!(
            *written + bytes.len() as u64 <= *size,
            "A pasted file is larger than announced"
        );
        if self.current.as_ref().is_none_or(|(i, _)| *i != index) {
            let file = std::fs::OpenOptions::new().append(true).open(&*path)?;
            self.current = Some((index, file));
        }
        self.current.as_mut().unwrap().1.write_all(bytes)?;
        *written += bytes.len() as u64;
        Ok(())
    }

    /// The stage, kept until delivery copies it, and the files in it.
    pub fn finish(self) -> Result<(tempfile::TempDir, Vec<PathBuf>)> {
        drop(self.current);
        for (path, size, written) in &self.files {
            ensure!(
                size == written,
                "{} arrived incomplete",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        Ok((self.stage, self.files.into_iter().map(|f| f.0).collect()))
    }
}

/// A file name that stays inside its folder.
fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    match name.trim() {
        "" | "." | ".." => "file".into(),
        _ if name.len() > 200 => {
            let mut end = 200;
            while !name.is_char_boundary(end) {
                end -= 1;
            }
            name[..end].to_owned()
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pastes_of_local_files_are_recognised() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("report one.pdf");
        let b = dir.path().join("notes.md");
        std::fs::write(&a, b"pdf").unwrap();
        std::fs::write(&b, b"md").unwrap();
        let (a_s, b_s) = (a.to_str().unwrap(), b.to_str().unwrap());
        // Unquoted with a space, as a single dropped file can paste.
        assert_eq!(local_paths(a_s), Some(vec![a.clone()]));
        // Shell-quoted, several, as Kitty pastes a multi-file drop.
        let quoted = shell_words::join([a_s, b_s]);
        assert_eq!(local_paths(&quoted), Some(vec![a.clone(), b.clone()]));
        // URIs, one per line.
        let uris = format!(
            "file://{}\r\nfile://{}\r\n",
            percent_encoding::utf8_percent_encode(a_s, percent_encoding::NON_ALPHANUMERIC)
                .to_string()
                .replace("%2F", "/"),
            b_s
        );
        assert_eq!(local_paths(&uris), Some(vec![a.clone(), b.clone()]));
        // Ordinary text, missing files, folders and relative paths stay text.
        assert_eq!(local_paths("hello world"), None);
        assert_eq!(local_paths(&format!("{a_s} and more")), None);
        assert_eq!(local_paths("/no/such/file.txt"), None);
        assert_eq!(local_paths(dir.path().to_str().unwrap()), None);
        assert_eq!(local_paths("notes.md"), None);
        assert_eq!(local_paths("file://otherhost/etc/hosts"), None);
        assert_eq!(local_paths(""), None);
    }

    #[test]
    fn a_transfer_arrives_whole_and_named_safely() {
        let root = tempfile::tempdir().unwrap();
        let header = Header {
            id: 7,
            text: "/Users/me/a.txt".into(),
            maybe_here: true,
            paths: vec!["/Users/me/a.txt".into(), "/x/../b".into(), "/y/e".into()],
            files: vec![
                FileHeader {
                    name: "a.txt".into(),
                    size: 5,
                },
                FileHeader {
                    name: "../a.txt".into(),
                    size: 2,
                },
                FileHeader {
                    name: "empty".into(),
                    size: 0,
                },
            ],
        };
        let message = format!("begin;{}", serde_json::to_string(&header).unwrap());
        let Message::Begin(header) = parse(&message).unwrap() else {
            panic!()
        };
        let mut incoming = Incoming::begin(&header, &root.path().join("pasted")).unwrap();
        for (index, bytes) in [(0, &b"hel"[..]), (0, b"lo"), (1, b"ok")] {
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            let Message::Data { id, index, bytes } =
                parse(&format!("data;7;{index};{encoded}")).unwrap()
            else {
                panic!()
            };
            assert_eq!(id, 7);
            incoming.data(index, &bytes).unwrap();
        }
        assert!(incoming.data(1, b"x").is_err(), "larger than announced");
        let (stage, paths) = incoming.finish().unwrap();
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"hello");
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"ok");
        assert_eq!(paths[1].file_name().unwrap(), ".._a.txt");
        assert_eq!(std::fs::read(&paths[2]).unwrap(), b"");
        assert!(paths.iter().all(|p| p.starts_with(stage.path())));
        assert!(matches!(parse("end;7").unwrap(), Message::End(7)));
    }

    #[test]
    fn an_incomplete_transfer_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let header = Header {
            id: 1,
            text: String::new(),
            maybe_here: false,
            paths: vec!["/a".into()],
            files: vec![FileHeader {
                name: "a".into(),
                size: 3,
            }],
        };
        let mut incoming = Incoming::begin(&header, root.path()).unwrap();
        incoming.data(0, b"ab").unwrap();
        assert!(incoming.finish().is_err());
    }
}

//! Programs that tell their terminal how to bring them back, with the Program
//! Resume Protocol (OSC 7577). Each terminal gets a random token in the first
//! process's environment (`OSC7577_TOKEN`); a report is believed only when its
//! MAC proves the sender holds that token and its time is current.
//!
//! A command is kept as data. It is never turned into shell text, and the
//! decoded arguments are only shown escaped.
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const TOKEN_ENV: &str = "OSC7577_TOKEN";
/// The spec's minimum is 2048 bytes for the whole sequence; longer reports
/// are read up to this size, and anything larger is ignored unread.
const SEQUENCE: usize = 8192;
const ARGV: usize = 64;
/// Reports more than this far from the clock, either way, are ignored.
const WINDOW: u64 = 60;
/// Owners remembered per terminal; the oldest report is forgotten first.
const OWNERS: usize = 32;
/// Keys this terminal implements, for a report's `need` list.
const KNOWN: [&str; 6] = ["pid", "time", "argv", "cwd", "clear", "need"];

/// A new random token: 64 characters from two version 4 UUIDs.
pub fn token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Command {
    pub argv: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}
impl Command {
    /// A program named bare (found on the PATH) or by an absolute path, no
    /// more than [`ARGV`] arguments, no control characters, and an absolute
    /// directory.
    pub fn valid(&self) -> bool {
        let Some(program) = self.argv.first() else {
            return false;
        };
        let bare = !program.is_empty()
            && !program.starts_with('-')
            && !program.contains(['/', '\\'])
            && !program
                .as_bytes()
                .get(1)
                .is_some_and(|c| *c == b':' && program.as_bytes()[0].is_ascii_alphabetic());
        (bare || program.starts_with('/'))
            && self.argv.len() <= ARGV
            && self
                .argv
                .iter()
                .chain(&self.cwd)
                .all(|text| !text.chars().any(char::is_control))
            && self.cwd.as_ref().is_none_or(|cwd| cwd.starts_with('/'))
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// Not provably from the token holder, or not current: changes nothing.
    Ignored,
    /// Authentic and current but invalid: the owner's command is removed.
    Rejected {
        pid: Option<u32>,
        time: u64,
    },
    Set {
        pid: u32,
        time: u64,
        command: Command,
    },
    Clear {
        pid: u32,
        time: u64,
    },
}

/// Read one report body (the text after `7577;`) against this terminal's
/// token, at `now` in Unix seconds.
pub fn verify(body: &[u8], token: &str, now: u64) -> Outcome {
    if body.len() + 8 > SEQUENCE {
        return Outcome::Ignored;
    }
    let Ok(body) = std::str::from_utf8(body) else {
        return Outcome::Ignored;
    };
    let Some((signed, mac)) = body.rsplit_once(":mac=") else {
        return Outcome::Ignored;
    };
    if mac.len() != 64 || !mac.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return Outcome::Ignored;
    }
    let mut hash = Sha256::new();
    hash.update(signed.as_bytes());
    hash.update(b":");
    hash.update(token.as_bytes());
    let expected = format!("{:x}", hash.finalize());
    // Compare without stopping at the first difference.
    if expected
        .bytes()
        .zip(mac.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        != 0
    {
        return Outcome::Ignored;
    }
    let pairs = signed
        .split(':')
        .map(|pair| pair.split_once('='))
        .collect::<Vec<_>>();
    let number = |key: &str| -> Option<u64> {
        let mut values = pairs.iter().flatten().filter(|(k, _)| *k == key);
        let value = values.next()?.1;
        (values.next().is_none()
            && value.bytes().all(|c| c.is_ascii_digit())
            && !value.starts_with('0'))
        .then(|| value.parse().ok())
        .flatten()
    };
    let Some(time) = number("time") else {
        return Outcome::Ignored;
    };
    if time.abs_diff(now) > WINDOW {
        return Outcome::Ignored;
    }
    let pid = number("pid")
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|pid| i32::try_from(*pid).is_ok());
    let reject = Outcome::Rejected { pid, time };
    let Some(pid) = pid else {
        return reject;
    };
    let mut keys = BTreeMap::new();
    for pair in &pairs {
        let Some((key, value)) = pair else {
            return reject;
        };
        if key.is_empty()
            || !key.bytes().all(|c| c.is_ascii_lowercase())
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.,+/=-".contains(&c))
            || keys.insert(*key, *value).is_some()
        {
            return reject;
        }
    }
    if let Some(need) = keys.get("need")
        && !need.split(',').all(|key| KNOWN.contains(&key))
    {
        return reject;
    }
    match (keys.get("argv"), keys.get("clear")) {
        (None, Some(&"1")) => Outcome::Clear { pid, time },
        (Some(argv), None) => {
            let decode = |value: &str| -> Option<String> {
                // Padding is optional, but when present it must be right.
                if value.contains('=') && !value.len().is_multiple_of(4) {
                    return None;
                }
                let bytes = base64::engine::GeneralPurpose::new(
                    &base64::alphabet::STANDARD,
                    base64::engine::GeneralPurposeConfig::new()
                        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
                )
                .decode(value)
                .ok()?;
                String::from_utf8(bytes)
                    .ok()
                    .filter(|text| !text.chars().any(char::is_control))
            };
            let Some(argv) = argv
                .split(',')
                .map(decode)
                .collect::<Option<Vec<_>>>()
                .filter(|argv| argv.len() <= ARGV)
            else {
                return reject;
            };
            let cwd = match keys.get("cwd").map(|cwd| decode(cwd)) {
                None => None,
                Some(Some(cwd)) => Some(cwd),
                Some(None) => return reject,
            };
            let command = Command { argv, cwd };
            if !command.valid() {
                return reject;
            }
            Outcome::Set { pid, time, command }
        }
        _ => reject,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Record {
    pub pid: u32,
    /// The owner's start time in clock ticks, so a reused PID is not it.
    pub start_ticks: u64,
    pub time: u64,
    #[serde(flatten)]
    pub command: Command,
}
#[derive(Default)]
struct Entry {
    time: u64,
    record: Option<Record>,
}
/// The commands a terminal holds, one per owning process.
#[derive(Default)]
pub struct Records {
    owners: BTreeMap<u32, Entry>,
}
impl Records {
    /// Apply a verified report. `owner` gives the start ticks of a PID that
    /// may own a command here (alive, this user's, on this terminal), or
    /// `None` to refuse it.
    pub fn apply(&mut self, outcome: Outcome, owner: impl Fn(u32) -> Option<u64>) -> bool {
        let (pid, time) = match &outcome {
            Outcome::Ignored | Outcome::Rejected { pid: None, .. } => return false,
            Outcome::Rejected {
                pid: Some(pid),
                time,
            }
            | Outcome::Set { pid, time, .. }
            | Outcome::Clear { pid, time } => (*pid, *time),
        };
        // A report older than the owner's last one is a replay or arrived
        // out of order.
        if self.owners.get(&pid).is_some_and(|entry| time < entry.time) {
            return false;
        }
        let entry = self.owners.entry(pid).or_default();
        entry.time = time;
        entry.record = match outcome {
            Outcome::Set { command, .. } => owner(pid).map(|start_ticks| Record {
                pid,
                start_ticks,
                time,
                command,
            }),
            _ => None,
        };
        while self.owners.len() > OWNERS {
            let oldest = self
                .owners
                .iter()
                .min_by_key(|(_, entry)| entry.time)
                .map(|(pid, _)| *pid);
            if let Some(pid) = oldest {
                self.owners.remove(&pid);
            }
        }
        true
    }
    /// Forget commands whose owner has gone: exited, or its PID reused.
    pub fn retain_running(&mut self, start_ticks: impl Fn(u32) -> Option<u64>) {
        for entry in self.owners.values_mut() {
            if entry
                .record
                .as_ref()
                .is_some_and(|record| start_ticks(record.pid) != Some(record.start_ticks))
            {
                entry.record = None;
            }
        }
    }
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.owners
            .values()
            .filter_map(|entry| entry.record.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: &str = "dummy-token-replace-me";
    const NOW: u64 = 1_795_543_200;
    fn signed(body: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(format!("{body}:{TOKEN}"));
        format!("{body}:mac={:x}", hash.finalize())
    }
    fn b64(text: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(text)
    }
    #[test]
    fn the_specs_examples_verify() {
        let set = "pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt:mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b";
        assert_eq!(
            verify(set.as_bytes(), TOKEN, NOW),
            Outcome::Set {
                pid: 74877,
                time: NOW,
                command: Command {
                    argv: vec![
                        "nvim".into(),
                        "-S".into(),
                        "/home/user/.local/state/nvim/sessions/8f2c1d.vim".into()
                    ],
                    cwd: None
                }
            }
        );
        let clear = "pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93";
        assert_eq!(
            verify(clear.as_bytes(), TOKEN, NOW + 60),
            Outcome::Clear {
                pid: 74877,
                time: NOW
            }
        );
        let lazygit = "pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1";
        let Outcome::Set { command, .. } = verify(lazygit.as_bytes(), TOKEN, NOW) else {
            panic!("lazygit example rejected");
        };
        assert_eq!(command.cwd.as_deref(), Some("/home/user/src/project"));
        let wrap = "pid=90412:time=1795543200:argv=cmVzdW1lLXdyYXA=,c3No,ZGV2Ym94:mac=e76149d0ba54a83570ffab0583867dacdfa23928ba9d18604f0badea88b62b65";
        assert!(matches!(
            verify(wrap.as_bytes(), TOKEN, NOW - 60),
            Outcome::Set { pid: 90412, .. }
        ));
        // The same report under another terminal's token proves nothing.
        assert_eq!(
            verify(wrap.as_bytes(), "another-terminals-token", NOW),
            Outcome::Ignored
        );
    }
    #[test]
    fn unprovable_reports_are_ignored_and_invalid_ones_rejected() {
        let ignored = [
            format!("pid=1:time={NOW}:clear=1:mac={}", "0".repeat(64)),
            format!("pid=1:time={NOW}:clear=1"),
            signed(&format!("pid=1:time={NOW}:clear=1")).replace(":clear=1", "") + ":clear=1",
            signed(&format!("pid=1:time={}:clear=1", NOW - 795_000_000)),
            signed(&format!("pid=1:time={}:clear=1", NOW + 61)),
            signed("pid=1:clear=1"),
            signed(&format!("pid=1:time=0{NOW}:clear=1")),
            signed(&format!("pid=1:time={NOW}:time={NOW}:clear=1")),
            format!(
                "{}:x={}",
                signed(&format!("pid=1:time={NOW}:clear=1")),
                "a".repeat(SEQUENCE)
            ),
        ];
        for report in ignored {
            assert_eq!(
                verify(report.as_bytes(), TOKEN, NOW),
                Outcome::Ignored,
                "{report}"
            );
        }
        let rejected = [
            format!("argv={}", b64("./run.sh")),
            format!("argv={}", b64("-rf")),
            format!("argv={}", b64("C:run")),
            format!("argv=,{}", b64("x")),
            "argv=".into(),
            format!("argv={}:clear=1", b64("vim")),
            "clear=2".into(),
            String::new(),
            format!("argv={}:cwd={}", b64("lazygit"), b64("project")),
            format!("argv={}:need=later", b64("vim")),
            format!("argv={}:argv={}", b64("vim"), b64("vim")),
            format!("argv={}", b64("vim\u{1b}]0;x")),
            format!("argv={}", b64("vim\u{85}")),
            "argv=bnZpbQ".to_owned() + "=",
            format!("argv={}", vec![b64("x"); ARGV + 1].join(",")),
            format!("argv={}:junk", b64("vim")),
            format!("argv={}:Bad=1", b64("vim")),
        ];
        for tail in rejected {
            let body = format!("pid=7:time={NOW}:{tail}");
            let body = body.trim_end_matches(':');
            assert_eq!(
                verify(signed(body).as_bytes(), TOKEN, NOW),
                Outcome::Rejected {
                    pid: Some(7),
                    time: NOW
                },
                "{tail}"
            );
        }
        // Without a usable owner nothing can be removed.
        for pid in ["pid=0", "pid=4294967296", "pid=2147483648", ""] {
            let body = format!("{pid}:time={NOW}:argv={}", b64("vim"));
            assert_eq!(
                verify(signed(body.trim_start_matches(':')).as_bytes(), TOKEN, NOW),
                Outcome::Rejected {
                    pid: None,
                    time: NOW
                },
                "{pid}"
            );
        }
        // Keys it does not know are read past unless the report needs them;
        // padding is optional, empty later arguments are kept.
        let body = format!(
            "pid=7:time={NOW}:argv=bnZpbQ,,{}:later=1:need=argv,cwd",
            b64("x")
        );
        assert!(matches!(
            verify(signed(&body).as_bytes(), TOKEN, NOW),
            Outcome::Set { command, .. } if command.argv == ["nvim", "", "x"]
        ));
    }
    #[test]
    fn records_follow_their_owner() {
        let set = |pid, time, program: &str| Outcome::Set {
            pid,
            time,
            command: Command {
                argv: vec![program.into()],
                cwd: None,
            },
        };
        let alive = |_| Some(5);
        let mut records = Records::default();
        assert!(records.apply(set(7, NOW, "pi"), alive));
        assert!(records.apply(set(8, NOW, "vim"), alive));
        // An earlier report for the same owner is a replay.
        assert!(!records.apply(set(7, NOW - 1, "old"), alive));
        assert!(records.apply(set(7, NOW, "pi2"), alive));
        let names = |records: &Records| {
            records
                .records()
                .map(|r| r.command.argv[0].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&records), ["pi2", "vim"]);
        // A rejected report removes the owner's command; a cleared one too.
        assert!(records.apply(
            Outcome::Rejected {
                pid: Some(8),
                time: NOW
            },
            alive
        ));
        assert_eq!(names(&records), ["pi2"]);
        assert!(records.apply(
            Outcome::Clear {
                pid: 7,
                time: NOW + 1
            },
            alive
        ));
        assert!(names(&records).is_empty());
        // A process that may not own a command here gets none.
        assert!(records.apply(set(9, NOW, "x"), |_| None));
        assert!(names(&records).is_empty());
        // An owner that exits, or whose PID is reused, loses its command.
        records.apply(set(10, NOW, "a"), alive);
        records.apply(set(11, NOW, "b"), alive);
        records.retain_running(|pid| (pid == 10).then_some(5));
        assert_eq!(names(&records), ["a"]);
        records.retain_running(|_| Some(6));
        assert!(names(&records).is_empty());
        // The terminal remembers a bounded number of owners.
        for pid in 100..100 + OWNERS as u32 + 5 {
            records.apply(set(pid, NOW + u64::from(pid), "x"), alive);
        }
        assert_eq!(records.owners.len(), OWNERS);
        assert!(!records.owners.contains_key(&100));
    }
}

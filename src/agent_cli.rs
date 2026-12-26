//! `starflux agent …`: shell commands for starting and driving agents in
//! STAR/FLUX panes, built on the automation API. See docs/agent-cli.md.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const USAGE: &str = "Usage:
  starflux agent start [--project P] [--label L] [--dir D] -- COMMAND [ARG…]
  starflux agent send PANE TEXT… [--no-submit] [--check SECONDS]
  starflux agent keys PANE KEY…
  starflux agent wait PANE [--state S]… [--exited] [--timeout SECONDS]
  starflux agent read PANE [--lines N]
  starflux agent status [PANE] [--project P] [--json]
  starflux agent skill

PANE is NUMBER or PROJECT:NUMBER. The project defaults to the one this
shell runs in ($STARFLUX_WORKSPACE).
Exit codes: 0 done, 1 error, 2 timed out, 3 prompt stalled, 4 pane exited.";

/// What `wait` waits for by default: the agent stopped working.
const SETTLED: &[&str] = &[
    "idle",
    "completed",
    "needs_input",
    "waiting_for_approval",
    "failed",
    "stopped",
];
const POLL: Duration = Duration::from_millis(400);

/// How a command ended, as its exit code.
pub enum Outcome {
    Done,
    TimedOut,
    Stalled,
    Exited,
}
impl Outcome {
    pub fn code(&self) -> i32 {
        match self {
            Self::Done => 0,
            Self::TimedOut => 2,
            Self::Stalled => 3,
            Self::Exited => 4,
        }
    }
}

pub fn run(args: &[String]) -> Result<Outcome> {
    let (verb, rest) = args
        .split_first()
        .map_or(("help", &[][..]), |(v, r)| (v.as_str(), r));
    match verb {
        "start" => start(rest),
        "send" => send(rest),
        "keys" => keys(rest),
        "wait" => wait(rest),
        "read" => read(rest),
        "status" => status(rest),
        "skill" => {
            print!("{}", include_str!("../docs/agent-skill.md"));
            Ok(Outcome::Done)
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(Outcome::Done)
        }
        _ => bail!("Unknown agent command: {}\n\n{USAGE}", verb.escape_debug()),
    }
}

/// A command's options and the words left over.
struct Options {
    flags: Vec<(String, Option<String>)>,
    words: Vec<String>,
}
impl Options {
    /// Split `args` into `--name value` options (names in `valued`), bare
    /// `--name` switches (names in `switches`) and words. Everything after
    /// `--` is a word.
    fn parse(args: &[String], valued: &[&str], switches: &[&str]) -> Result<Self> {
        let mut flags = Vec::new();
        let mut words = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                words.extend(args.by_ref().cloned());
                break;
            }
            let Some(name) = arg.strip_prefix("--") else {
                words.push(arg.clone());
                continue;
            };
            if valued.contains(&name) {
                let value = args
                    .next()
                    .with_context(|| format!("--{name} needs a value"))?;
                flags.push((name.into(), Some(value.clone())));
            } else if switches.contains(&name) {
                flags.push((name.into(), None));
            } else {
                bail!("Unknown option --{name}\n\n{USAGE}");
            }
        }
        Ok(Self { flags, words })
    }
    fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }
    fn values(&self, name: &str) -> Vec<&str> {
        self.flags
            .iter()
            .filter(|(n, _)| n == name)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }
    fn seconds(&self, name: &str, default: f64) -> Result<Duration> {
        let seconds = self.value(name).map_or(Ok(default), str::parse::<f64>)?;
        ensure!(
            seconds.is_finite() && (0.0..=3600.0).contains(&seconds),
            "--{name} takes 0 to 3600 seconds"
        );
        Ok(Duration::from_secs_f64(seconds))
    }
}

fn resolve_project(explicit: Option<&str>) -> Result<String> {
    if let Some(project) = explicit {
        return Ok(project.to_owned());
    }
    std::env::var("STARFLUX_WORKSPACE")
        .ok()
        .filter(|p| !p.is_empty())
        .context("Name the project with --project or PROJECT:PANE; this shell is not in a STAR/FLUX pane")
}

/// Resolve `PANE` or `PROJECT:PANE`.
fn pane(word: Option<&String>) -> Result<(String, u8)> {
    let word = word.context(format!("Name the pane\n\n{USAGE}"))?;
    project_pane(word, None)
}

fn project_pane(word: &str, explicit: Option<&str>) -> Result<(String, u8)> {
    let (project, number) = match word.rsplit_once(':') {
        Some((project, number)) => {
            ensure!(
                explicit.is_none_or(|name| name == project),
                "Conflicting projects in pane and --project"
            );
            (project.to_owned(), number)
        }
        None => (resolve_project(explicit)?, word),
    };
    let number: u8 = number
        .parse()
        .ok()
        .filter(|n| (1..=32).contains(n))
        .with_context(|| format!("Not a pane number: {}", word.escape_debug()))?;
    Ok((project, number))
}

/// The pane as it is now: its guarded target and status.
fn get(project: &str, number: u8) -> Result<Value> {
    crate::automation::call("panes.get", json!({"project":project,"pane":number}))
}

fn state(pane: &Value) -> &str {
    pane["status"]["state"].as_str().unwrap_or("unknown")
}

fn exited(pane: &Value) -> bool {
    pane["status"]["exited"] == true
}

/// The visible text of a pane, without terminal styling.
fn screen(project: &str, number: u8) -> Result<String> {
    let capture =
        crate::automation::call("panes.capture", json!({"project":project,"pane":number}))?;
    Ok(plain(capture["text"].as_str().unwrap_or_default()))
}

/// Remove escape sequences and trailing blanks from captured text.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        if chars.next_if_eq(&'[').is_some() {
            while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
        } else {
            chars.next();
        }
    }
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    let end = lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map_or(0, |i| i + 1);
    lines[..end].join("\n")
}

fn start(args: &[String]) -> Result<Outcome> {
    let options = Options::parse(args, &["project", "label", "dir"], &[])?;
    ensure!(
        !options.words.is_empty(),
        "Give the command to start after --\n\n{USAGE}"
    );
    let project = resolve_project(options.value("project"))?;
    let directory = match options.value("dir") {
        Some(dir) => std::path::absolute(dir)?,
        None => std::env::current_dir()?,
    };
    let mut params = json!({
        "project": project,
        "argv": options.words,
        "directory": directory.to_str().context("The directory is not UTF-8")?,
    });
    if let Some(label) = options.value("label") {
        params["label"] = json!(label);
    }
    let created = crate::automation::call("panes.create", params)?;
    println!(
        "{}:{}",
        created["project"].as_str().unwrap_or(&project),
        created["pane"]
    );
    Ok(Outcome::Done)
}

fn send(args: &[String]) -> Result<Outcome> {
    let options = Options::parse(args, &["check"], &["no-submit"])?;
    let (project, number) = pane(options.words.first())?;
    let text = options.words[1..].join(" ");
    ensure!(!text.is_empty(), "Give the text to send\n\n{USAGE}");
    let submit = !options.has("no-submit");
    let check = options.seconds("check", 8.0)?;
    let before = get(&project, number)?;
    ensure!(!exited(&before), "The pane's program has exited");
    crate::automation::call(
        "panes.send",
        json!({"target":before["target"],"text":text,"submit":submit}),
    )?;
    if !submit || check.is_zero() {
        return Ok(Outcome::Done);
    }
    // A submitted prompt should make the program react. If it does not, the
    // prompt may be sitting unsent in its input box: press Enter once more.
    for attempt in 0..2 {
        if reacted(&project, number, state(&before), check)? {
            return Ok(Outcome::Done);
        }
        if attempt == 0 {
            let current = get(&project, number)?;
            crate::automation::call(
                "panes.keys",
                json!({"target":current["target"],"keys":["enter"]}),
            )?;
        }
    }
    eprintln!(
        "The prompt looks stalled: the program has not reacted after Enter was pressed again."
    );
    Ok(Outcome::Stalled)
}

/// Whether the program reacted within `within`: it reports working, its
/// state changed, or its screen changed once the input settled.
fn reacted(project: &str, number: u8, was: &str, within: Duration) -> Result<bool> {
    let start = Instant::now();
    let mut settled = screen(project, number)?;
    // Let a paste finish rendering before treating the screen as the baseline.
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(300));
        let next = screen(project, number)?;
        if next == settled {
            break;
        }
        settled = next;
    }
    loop {
        let pane = get(project, number)?;
        let now = state(&pane);
        if exited(&pane) || now == "working" || (now != was && now != "unknown") {
            return Ok(true);
        }
        if screen(project, number)? != settled {
            return Ok(true);
        }
        if start.elapsed() >= within {
            return Ok(false);
        }
        std::thread::sleep(POLL);
    }
}

fn keys(args: &[String]) -> Result<Outcome> {
    let (project, number) = pane(args.first())?;
    ensure!(args.len() > 1, "Give the keys to press\n\n{USAGE}");
    let current = get(&project, number)?;
    crate::automation::call(
        "panes.keys",
        json!({"target":current["target"],"keys":&args[1..]}),
    )?;
    Ok(Outcome::Done)
}

fn wait(args: &[String]) -> Result<Outcome> {
    let options = Options::parse(args, &["state", "timeout"], &["exited"])?;
    let (project, number) = pane(options.words.first())?;
    let timeout = options.seconds("timeout", 600.0)?;
    let wanted = options.values("state");
    for state in &wanted {
        ensure!(
            SETTLED.contains(state) || matches!(*state, "working" | "unknown"),
            "Unknown state {}: use working, {}",
            state.escape_debug(),
            SETTLED.join(", ")
        );
    }
    let wanted: &[&str] = if wanted.is_empty() { SETTLED } else { &wanted };
    let start = Instant::now();
    loop {
        let pane = get(&project, number)?;
        if exited(&pane) {
            println!("exited");
            return Ok(if options.has("exited") {
                Outcome::Done
            } else {
                Outcome::Exited
            });
        }
        if !options.has("exited") && wanted.contains(&state(&pane)) {
            println!("{}", state(&pane));
            return Ok(Outcome::Done);
        }
        if start.elapsed() >= timeout {
            println!("{}", state(&pane));
            return Ok(Outcome::TimedOut);
        }
        std::thread::sleep(POLL);
    }
}

fn read(args: &[String]) -> Result<Outcome> {
    let options = Options::parse(args, &["lines"], &[])?;
    let (project, number) = pane(options.words.first())?;
    let text = screen(&project, number)?;
    let lines: Vec<&str> = text.lines().collect();
    let keep = match options.value("lines") {
        Some(n) => n.parse::<usize>().context("--lines takes a number")?,
        None => lines.len(),
    };
    for line in &lines[lines.len().saturating_sub(keep)..] {
        println!("{line}");
    }
    Ok(Outcome::Done)
}

fn status(args: &[String]) -> Result<Outcome> {
    let options = Options::parse(args, &["project"], &["json"])?;
    let json = options.has("json");
    let panes = if let Some(word) = options.words.first() {
        let (project, number) = project_pane(word, options.value("project"))?;
        vec![(project, number)]
    } else {
        let project = resolve_project(options.value("project"))?;
        let list = crate::automation::call("panes.list", json!({"project":project}))?;
        list["panes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["pane"].as_u64())
            .map(|n| (project.clone(), n as u8))
            .collect()
    };
    for (project, number) in panes {
        let pane = match crate::automation::call(
            "panes.get",
            json!({"project":project,"pane":number,"allow_unavailable":true}),
        ) {
            Ok(pane) => pane,
            Err(error) => {
                eprintln!("{project}:{number}: {error:#}");
                continue;
            }
        };
        if json {
            println!(
                "{}",
                json!({
                    "pane": format!("{project}:{number}"),
                    "label": pane["label"],
                    "state": state(&pane),
                    "agent": pane["status"]["agent"],
                    "reported": pane["status"]["health"]["confidence"] == "reported",
                    "exited": exited(&pane),
                })
            );
        } else {
            println!(
                "{project}:{number}\t{}\t{}\t{}",
                if exited(&pane) {
                    "exited"
                } else {
                    state(&pane)
                },
                pane["status"]["agent"].as_str().unwrap_or("-"),
                pane["label"].as_str().unwrap_or("")
            );
        }
    }
    Ok(Outcome::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }
    #[test]
    fn options_split_flags_switches_and_the_command_after_dashes() {
        let o = Options::parse(
            &words("--label x 3 --no-submit -- claude --model y"),
            &["label"],
            &["no-submit"],
        )
        .unwrap();
        assert_eq!(o.value("label"), Some("x"));
        assert!(o.has("no-submit"));
        assert_eq!(o.words, words("3 claude --model y"));
        assert!(Options::parse(&words("--bogus"), &[], &[]).is_err());
        assert!(Options::parse(&words("--label"), &["label"], &[]).is_err());
    }
    #[test]
    fn status_respects_explicit_project_for_a_numbered_pane() {
        for pane in ["1", "flux-a:1"] {
            assert_eq!(
                project_pane(pane, Some("flux-a")).unwrap(),
                ("flux-a".into(), 1)
            );
        }
        assert!(project_pane("flux-b:1", Some("flux-a")).is_err());
    }
    #[test]
    fn panes_are_named_by_number_or_project_and_number() {
        assert_eq!(
            pane(Some(&"work-1:7".into())).unwrap(),
            ("work-1".into(), 7)
        );
        assert!(pane(Some(&"work-1:33".into())).is_err());
        assert!(pane(Some(&"work-1:x".into())).is_err());
    }
    #[test]
    fn captured_text_loses_styling_and_trailing_blank_lines() {
        assert_eq!(
            plain("\x1b[0mhello   \n\x1b[1;31mred\x1b[0m\n   \n\n"),
            "hello\nred"
        );
    }
}

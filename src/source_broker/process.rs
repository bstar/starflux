//! Bounded foreground identity inspection. Command arguments stay on this host;
//! only a recognized harness family and verified process identity are exported.
use super::*;
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct Agent {
    pub pid: u32,
    pub start_ticks: u64,
    pub family: String,
}
#[derive(Serialize)]
pub struct Observation {
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub agent: Option<Agent>,
}
/// The agent a command line runs: its program, or the script an interpreter
/// such as node or python runs. Other programs' arguments are not agents:
/// `vim pi` edits a file.
fn family(argv: &[String]) -> Option<String> {
    let base = |arg: &String| Path::new(arg).file_name()?.to_str().map(str::to_owned);
    let program = base(argv.first()?)?;
    let interpreter = matches!(program.as_str(), "node" | "nodejs" | "bun" | "deno")
        || program.starts_with("python");
    // A shell runs a script by its path when the kernel follows a `#!` line.
    let shell = matches!(program.as_str(), "sh" | "bash" | "dash" | "zsh");
    let script = (interpreter || shell)
        .then(|| argv[1..].iter().find(|arg| !arg.starts_with('-')))
        .flatten()
        .filter(|script| interpreter || script.starts_with('/'));
    for arg in std::iter::once(&argv[0]).chain(script) {
        let name = base(arg)?;
        let name = name.trim_end_matches(".js").trim_end_matches(".mjs");
        let family = match name {
            "codex" => "codex",
            "claude" | "claude-code" => "claude",
            "gemini" | "gemini-cli" => "gemini",
            "opencode" => "opencode",
            "aider" => "aider",
            "pi" => "pi",
            "grok" => "grok",
            "kiro" | "kiro-cli" => "kiro",
            "qwen" => "qwen",
            "agy" | "antigravity" => "antigravity",
            "hermes" => "hermes",
            "letta" => "letta",
            "cline" => "cline",
            "droid" => "droid",
            "crush" => "crush",
            "amp" => "amp",
            "goose" => "goose",
            "cursor-agent" => "cursor",
            "copilot" => "copilot",
            "kimi" => "kimi",
            _ => continue,
        };
        return Some(family.into());
    }
    None
}
/// `reported` names the program that told the terminal its status (OSC 7501)
/// while it is in front: when no known agent runs, the foreground group
/// leader is that program, an agent by its own account.
pub fn inspect(reference: &Reference, reported: Option<&str>) -> Result<Observation> {
    ensure!(
        start_ticks(reference.pid)? == reference.start_ticks,
        "Native process changed"
    );
    let root = fs::read_to_string(format!("/proc/{}/stat", reference.pid))?;
    let foreground = root
        .rsplit_once(')')
        .context("Invalid native process status")?
        .1
        .split_whitespace()
        .nth(5)
        .and_then(|s| s.parse::<u32>().ok())
        .context("Native foreground group unavailable")?;
    let mut command = root
        .split_once('(')
        .and_then(|(_, s)| s.rsplit_once(')'))
        .map(|(s, _)| s.to_owned())
        .unwrap_or_default();
    let mut cwd = fs::read_link(format!("/proc/{}/cwd", reference.pid)).ok();
    // The foreground group leader is visited first: a supervisor that
    // adopts orphans can hold many unrelated descendants, and the walk
    // below is bounded.
    let mut pending = vec![reference.pid, foreground];
    let mut seen = std::collections::BTreeSet::new();
    let mut agent = None;
    while let Some(pid) = pending.pop() {
        if seen.len() >= 64 {
            break;
        }
        if !seen.insert(pid) {
            continue;
        }
        let path = PathBuf::from(format!("/proc/{pid}"));
        let Ok(stat) = fs::read_to_string(path.join("stat")) else {
            continue;
        };
        let Some((_, fields)) = stat.rsplit_once(')') else {
            continue;
        };
        let fields = fields.split_whitespace().collect::<Vec<_>>();
        let ticks = fields.get(19).and_then(|s| s.parse().ok());
        if fields.get(2).and_then(|s| s.parse::<u32>().ok()) == Some(foreground) {
            let comm = stat
                .split_once('(')
                .and_then(|(_, s)| s.rsplit_once(')'))
                .map(|(s, _)| s.to_owned())
                .unwrap_or_default();
            if pid == foreground && ticks.is_some() && start_ticks(pid).ok() == ticks {
                command = comm.clone();
                cwd = fs::read_link(path.join("cwd")).ok();
            }
            let mut file = fs::File::open(path.join("cmdline"))?;
            let mut bytes = Vec::new();
            (&mut file).take(32769).read_to_end(&mut bytes)?;
            if bytes.len() <= 32768 {
                let argv = bytes
                    .split(|b| *b == 0)
                    .filter(|b| !b.is_empty())
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .collect::<Vec<_>>();
                if let Some(family) = family(&argv).or_else(|| family(std::slice::from_ref(&comm)))
                    && let Some(ticks) = ticks
                    && start_ticks(pid).ok() == Some(ticks)
                {
                    command = comm;
                    agent = Some(Agent {
                        pid,
                        start_ticks: ticks,
                        family,
                    });
                    cwd = fs::read_link(path.join("cwd")).ok();
                    break;
                }
            }
        }
        if let Ok(children) = fs::read_to_string(path.join(format!("task/{pid}/children"))) {
            pending.extend(
                children
                    .split_whitespace()
                    .filter_map(|s| s.parse::<u32>().ok())
                    .take(64),
            );
        }
    }
    if agent.is_none()
        && let Some(family) = reported
        && let Ok(stat) = fs::read_to_string(format!("/proc/{foreground}/stat"))
        && let Some(ticks) = stat_fields(&stat).and_then(|f| f.get(19).and_then(|s| s.parse().ok()))
        && start_ticks(foreground).ok() == Some(ticks)
    {
        command = stat
            .split_once('(')
            .and_then(|(_, s)| s.rsplit_once(')'))
            .map_or(command, |(s, _)| s.to_owned());
        cwd = fs::read_link(format!("/proc/{foreground}/cwd"))
            .ok()
            .or(cwd);
        agent = Some(Agent {
            pid: foreground,
            start_ticks: ticks,
            family: family.to_owned(),
        });
    }
    ensure!(
        start_ticks(reference.pid)? == reference.start_ticks,
        "Native process changed"
    );
    Ok(Observation {
        command,
        cwd,
        agent,
    })
}
/// Whether the agent still has a background job: a live child that left the
/// agent's process group, as its background shells and monitors do. An agent's
/// screen keeps naming a job it started until it next redraws, so the screen
/// alone cannot say the job has ended.
pub fn has_background_job(agent: &Agent) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{}/stat", agent.pid)) else {
        return false;
    };
    let Some(group) = stat_fields(&stat).and_then(|f| f.get(2).and_then(|s| s.parse().ok())) else {
        return false;
    };
    if start_ticks(agent.pid).ok() != Some(agent.start_ticks) {
        return false;
    }
    let Ok(tasks) = fs::read_dir(format!("/proc/{}/task", agent.pid)) else {
        return false;
    };
    tasks
        .flatten()
        .take(256)
        .filter_map(|task| fs::read_to_string(task.path().join("children")).ok())
        .flat_map(|children| {
            children
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok())
                .take(64)
                .collect::<Vec<_>>()
        })
        .any(|child| {
            fs::read_to_string(format!("/proc/{child}/stat"))
                .is_ok_and(|stat| detached_job(&stat, group))
        })
}
fn stat_fields(stat: &str) -> Option<Vec<&str>> {
    Some(stat.rsplit_once(')')?.1.split_whitespace().collect())
}
fn detached_job(stat: &str, agent_group: u32) -> bool {
    stat_fields(stat).is_some_and(|f| {
        !matches!(f.first(), Some(&"Z" | &"X" | &"x"))
            && f.get(2)
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|g| g != agent_group)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn argv(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }
    #[test]
    fn agents_are_known_by_their_program_or_script() {
        for (command, expected) in [
            ("/usr/lib/pi-coding-agent/pi", "pi"),
            ("node /usr/lib/node_modules/.bin/gemini", "gemini"),
            (
                "/home/u/.local/share/runtime/bin/opencode --continue",
                "opencode",
            ),
            ("python3 /home/u/.local/bin/hermes chat", "hermes"),
            ("kiro-cli chat", "kiro"),
            ("agy --conversation x", "antigravity"),
            ("cursor-agent", "cursor"),
            ("node /opt/droid.mjs", "droid"),
            ("/bin/sh /usr/bin/pi", "pi"),
        ] {
            assert_eq!(
                family(&argv(command)).as_deref(),
                Some(expected),
                "{command}"
            );
        }
        for command in [
            "bash -l",
            "node server.js",
            "vim pi",
            "less codex.log",
            "bash pi",
            "/usr/bin/python3 -m http.server",
        ] {
            assert_eq!(family(&argv(command)), None, "{command}");
        }
    }
    #[test]
    fn only_live_children_outside_the_agent_group_are_background_jobs() {
        let shell = "539699 (bash) S 3661575 539699 539699 0 -1 4194560 0";
        let zombie = "3661577 (omarchy-agent-a) Z 3661575 3661575 53887 34816 3661575 0";
        let helper = "4000 (mcp server) S 3661575 3661575 53887 34816 3661575 0";
        assert!(detached_job(shell, 3661575));
        assert!(!detached_job(zombie, 3661575));
        assert!(!detached_job(helper, 3661575));
    }
}

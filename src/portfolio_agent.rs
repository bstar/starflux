//! The portfolio agent: an ordinary Claude Code or Codex terminal that can
//! see and work in every project of a portfolio. STAR/FLUX only writes a
//! short project list and starts the CLI with each local project added as
//! a working directory; the agent asks for permission as it always does.
use crate::runtime::Config;
use anyhow::Result;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    Claude,
    Codex,
}

impl Cli {
    pub fn name(self) -> &'static str {
        match self {
            Cli::Claude => "Claude Code",
            Cli::Codex => "Codex",
        }
    }
}

/// Where a project lives, as the agent should reach it.
#[derive(Debug, PartialEq, Eq)]
struct Member {
    name: String,
    directory: String,
    /// The SSH host and optional SSH config for a project on another machine.
    host: Option<(String, Option<PathBuf>)>,
}

fn members(projects: &[Config]) -> Vec<Member> {
    projects
        .iter()
        .map(|p| Member {
            name: p.label.clone().unwrap_or_else(|| p.workspace.clone()),
            directory: p.directory.clone().unwrap_or_else(|| "~".into()),
            host: p.host.clone().map(|h| (h, p.ssh_config.clone())),
        })
        .collect()
}

fn expand(directory: &str, home: &Path) -> PathBuf {
    match directory.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(directory),
    }
}

/// The instructions the agent starts with: the portfolio's projects and
/// how to reach each one.
fn brief(portfolio: &str, members: &[Member]) -> String {
    let mut text = format!(
        "# Portfolio agent: {portfolio}\n\n\
         You work across every project in the \"{portfolio}\" portfolio. The user gives \
         you tasks that span these projects, such as \"make sure all projects are \
         committed and pushed to main\".\n\n## Projects\n\n"
    );
    for m in members {
        match &m.host {
            None => text.push_str(&format!("- **{}**: `{}`\n", m.name, m.directory)),
            Some((host, config)) => {
                let ssh = match config {
                    Some(c) => format!(
                        "ssh -F {} {host}",
                        shell_words::quote(&c.display().to_string())
                    ),
                    None => format!("ssh {host}"),
                };
                text.push_str(&format!(
                    "- **{}**: `{}` on `{host}`. Run commands there with `{ssh} 'cd {} && …'`\n",
                    m.name,
                    m.directory,
                    shell_words::quote(&m.directory)
                ));
            }
        }
    }
    text.push_str(
        "\n## How to work\n\n\
         - Check each project's actual state yourself, for example with `git -C <dir> status`.\n\
         - Work through the projects one at a time, then give a short summary per project.\n\
         - Ask before anything destructive or hard to undo, such as force pushes, \
         rewriting history, or deleting branches or files.\n",
    );
    text
}

/// The command line for the agent. Nothing goes before the CLI's name:
/// Claude Code's session hook repeats that prefix once per hook event, and
/// a long one makes the launch too large for the source broker.
fn command(cli: Cli, root: &Path, brief: &Path, directories: &[PathBuf]) -> Vec<String> {
    let mut argv = match cli {
        Cli::Claude => vec!["claude".to_owned()],
        // Codex starts in the agent's directory, where it reads AGENTS.md.
        Cli::Codex => vec!["codex".to_owned(), "-C".into(), root.display().to_string()],
    };
    for d in directories {
        argv.push("--add-dir".into());
        argv.push(d.display().to_string());
    }
    if cli == Cli::Claude {
        argv.push("--append-system-prompt-file".into());
        argv.push(brief.display().to_string());
    }
    argv
}

/// Writes the portfolio's project list and returns the agent's command.
pub fn prepare(cli: Cli, id: &str, portfolio: &str, projects: &[Config]) -> Result<Vec<String>> {
    let root = crate::project_state::data_root()?
        .join("portfolio-agents")
        .join(id);
    let members = members(projects);
    let path = root.join("AGENTS.md");
    starcore::fs::write_private(&path, brief(portfolio, &members).as_bytes())?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut directories: Vec<PathBuf> = Vec::new();
    for m in members.iter().filter(|m| m.host.is_none()) {
        let d = expand(&m.directory, &home);
        if !directories.contains(&d) {
            directories.push(d);
        }
    }
    Ok(command(cli, &root, &path, &directories))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn member(name: &str, dir: &str, host: Option<&str>) -> Member {
        Member {
            name: name.into(),
            directory: dir.into(),
            host: host.map(|h| (h.into(), None)),
        }
    }
    #[test]
    fn brief_lists_local_and_remote_projects() {
        let text = brief(
            "STAR",
            &[
                member("starflux", "~/projects/starflux", None),
                member("box", "/srv/box", Some("vm")),
            ],
        );
        assert!(text.contains("- **starflux**: `~/projects/starflux`"));
        assert!(text.contains("on `vm`. Run commands there with `ssh vm 'cd /srv/box && …'`"));
    }
    #[test]
    fn commands_add_each_directory() {
        let dirs = [PathBuf::from("/a"), PathBuf::from("/b c")];
        let root = Path::new("/r");
        let brief = Path::new("/r/AGENTS.md");
        let claude = command(Cli::Claude, root, brief, &dirs);
        assert_eq!(
            claude,
            [
                "claude",
                "--add-dir",
                "/a",
                "--add-dir",
                "/b c",
                "--append-system-prompt-file",
                "/r/AGENTS.md"
            ]
        );
        let codex = command(Cli::Codex, root, brief, &dirs);
        assert_eq!(
            codex,
            ["codex", "-C", "/r", "--add-dir", "/a", "--add-dir", "/b c"]
        );
    }
    #[test]
    fn hooked_claude_command_fits_the_source_broker() {
        let root = Path::new(
            "/home/someone-with-a-long-name/.local/share/starflux/projects/portfolio-agents/0123456789abcdef0123456789abcdef",
        );
        let dirs: Vec<PathBuf> = (0..20)
            .map(|i| {
                PathBuf::from(format!(
                    "/home/someone-with-a-long-name/projects/portfolio/project-{i}"
                ))
            })
            .collect();
        let argv = crate::agent_hooks::with_session_hook(
            command(Cli::Claude, root, &root.join("AGENTS.md"), &dirs),
            "/home/someone-with-a-long-name/projects/star/starflux/target/release/starflux",
            Some("custom:starflux-system"),
        );
        assert!(argv.iter().any(|a| a == "--settings"));
        assert!(
            argv.len() <= 64 && argv.iter().all(|a| a.len() <= 4096),
            "{}",
            argv.iter().map(String::len).max().unwrap()
        );
    }
    #[test]
    fn home_directories_expand() {
        let home = Path::new("/home/u");
        assert_eq!(expand("~", home), PathBuf::from("/home/u"));
        assert_eq!(expand("~/p", home), PathBuf::from("/home/u/p"));
        assert_eq!(expand("/x", home), PathBuf::from("/x"));
    }
}

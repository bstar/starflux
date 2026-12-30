//! Opt-in import of checklists from the folder map. Never follow document
//! links, write a source file, or interpret a checkbox as launch permission.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

const FILES: [&str; 5] = ["TASKS.md", "PLAN.md", "GOALS.md", "ROADMAP.md", "TODO.md"];

pub fn sources(config: &Config) -> Result<Vec<String>> {
    let root = folders::root(config).context("Open a folder first")?;
    folders::refresh(config)?;
    let mut files = Vec::new();
    for project in std::iter::once(String::new()).chain(folders::children(config)?) {
        if !relative(&project) || !plain(&project, 256) {
            continue;
        }
        let dir = root.join(&project);
        for name in FILES {
            if dir.join(name).symlink_metadata().is_ok_and(|m| m.is_file()) {
                files.push(Path::new(&project).join(name).display().to_string());
            }
        }
    }
    Ok(files)
}

pub fn preview(config: &Config, file: &str, plan: &Plan) -> Result<Plan> {
    let root = folders::root(config).context("Open a folder first")?;
    let path = root.join(file);
    ensure!(
        relative(file)
            && path
                .file_name()
                .is_some_and(|n| FILES.iter().any(|f| n == *f))
            && path.canonicalize()? == path,
        "Choose a checklist inside this folder without symbolic links"
    );
    let bytes = read_file(&path, 512 * 1024)?.context("Checklist disappeared")?;
    let text = std::str::from_utf8(&bytes).context("Checklist must be UTF-8")?;
    parse(text, file, plan)
}

static LINKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]+\)").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u)^[A-Z]+-?[0-9]+\b").unwrap());
static REFERENCES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u)\b[A-Z]+-?[0-9]+\b").unwrap());

fn clean(s: &str) -> String {
    LINKS
        .replace_all(s, "$1")
        .replace("**", "")
        .replace('`', "")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Only an explicitly gated roadmap declares an order. Ordinary tables and
// prose must not turn into work simply because they contain project names.
fn columns(line: &str) -> Option<[&str; 3]> {
    let text = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    let mut parts = text.split('|').map(str::trim);
    let fields = [parts.next()?, parts.next()?, parts.next()?];
    parts.next().is_none().then_some(fields)
}

fn gates(header: &str, separator: &str) -> bool {
    columns(header).is_some_and(|[gate, deliverable, evidence]| {
        gate.eq_ignore_ascii_case("Gate")
            && deliverable.eq_ignore_ascii_case("Deliverable")
            && (evidence.eq_ignore_ascii_case("Evidence required to advance")
                || evidence.eq_ignore_ascii_case("Evidence"))
    }) && columns(separator).is_some_and(|fields| {
        fields.iter().all(|s| {
            let dashes = s.trim_matches(':');
            dashes.len() >= 3 && dashes.bytes().all(|b| b == b'-')
        })
    })
}

struct Record {
    task: Task,
    line: usize,
    code: Option<String>,
    depends: String,
    previous_gate: Option<usize>,
}

fn parse(text: &str, file: &str, plan: &Plan) -> Result<Plan> {
    let project = Path::new(file)
        .parent()
        .unwrap_or(Path::new(""))
        .display()
        .to_string();
    let mut result = plan.clone();
    let mut goal = "General".to_string();
    let mut fence = None;
    let mut records = Vec::new();
    let mut occurrences = BTreeMap::new();
    let mut lines = text.lines().enumerate().peekable();
    while let Some((i, line)) = lines.next() {
        let line = line.trim();
        if let Some(mark) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            if fence == Some(mark) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(mark);
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if line.starts_with('|') && lines.peek().is_some_and(|(_, next)| gates(line, next)) {
            lines.next();
            let mut previous_gate = None;
            while let Some(&(index, row)) = lines.peek() {
                if !row.trim_start().starts_with('|') {
                    break;
                }
                lines.next();
                let [label, deliverable, evidence] = columns(row).with_context(|| {
                    format!("Expected three roadmap columns on line {}", index + 1)
                })?;
                let number = index + 1;
                ensure!(
                    !label.is_empty() && !deliverable.is_empty() && !evidence.is_empty(),
                    "Missing gate, deliverable or evidence on line {number}"
                );
                ensure!(records.len() < LIMIT, "Checklist exceeds {LIMIT} tasks");
                let mut task = Task::new(0);
                task.title = clean(label);
                task.goal = goal.clone();
                task.project = project.clone();
                task.brief = format!("{} · Evidence · {}", clean(deliverable), clean(evidence));
                let code = CODE.find(&task.title).map(|m| m.as_str().to_owned());
                records.push(Record {
                    task,
                    line: number,
                    code,
                    depends: String::new(),
                    previous_gate,
                });
                previous_gate = Some(number);
            }
            continue;
        }
        if line.starts_with('#')
            && let Some(name) = line.trim_start_matches('#').strip_prefix(' ')
        {
            let name = clean(name);
            if !name.is_empty() {
                goal = name.chars().take(120).collect();
            }
            continue;
        }
        let Some(item) = ["- ", "* ", "+ "].iter().find_map(|p| line.strip_prefix(p)) else {
            continue;
        };
        let (done, text) = if let Some(t) = item.strip_prefix("[ ] ") {
            (false, t)
        } else if let Some(t) = item
            .strip_prefix("[x] ")
            .or_else(|| item.strip_prefix("[X] "))
        {
            (true, t)
        } else {
            continue;
        };
        let text = clean(text);
        if text.is_empty() {
            continue;
        }
        ensure!(records.len() < LIMIT, "Checklist exceeds {LIMIT} tasks");
        let code = CODE.find(&text).map(|m| m.as_str().to_owned());
        let (body, deps) = text.split_once("Depends:").unwrap_or((&text, ""));
        let title = body
            .split_once(". ")
            .map_or(body, |(first, _)| first)
            .trim();
        let mut task = Task::new(0);
        task.title = title.chars().take(160).collect();
        if task.title.len() < title.len()
            && !title[task.title.len()..].starts_with(' ')
            && let Some(end) = task.title.rfind(' ')
        {
            task.title.truncate(end);
        }
        task.goal = goal.clone();
        task.project = project.clone();
        if task.title != body.trim() {
            task.brief = body
                .strip_prefix(&task.title)
                .unwrap_or(body)
                .trim_start_matches([' ', '.'])
                .trim_end()
                .to_owned();
            ensure!(
                plain(&task.brief, 2048),
                "Task on line {} exceeds the brief limit",
                i + 1
            );
        }
        if done {
            task.stage = Stage::Done;
        }
        records.push(Record {
            task,
            line: i + 1,
            code,
            depends: deps.to_owned(),
            previous_gate: None,
        });
    }
    for code in records.iter().filter_map(|r| r.code.as_ref()) {
        *occurrences.entry(code.clone()).or_insert(0) += 1;
    }
    ensure!(
        !records.is_empty(),
        "No Markdown checkboxes or delivery gates found in {file}"
    );
    let mut indices = BTreeMap::new();
    let mut seen = BTreeMap::new();
    let mut edges = vec![];
    let mut by_line = BTreeMap::new();
    for Record {
        mut task,
        line,
        code,
        depends,
        previous_gate,
    } in records
    {
        let unique = code.filter(|c| occurrences[c] == 1);
        let key = match &unique {
            Some(code) => code.clone(),
            None => {
                let label = format!("{} / {}", task.goal, task.title);
                let n = seen.entry(label.clone()).or_insert(0);
                *n += 1;
                format!("{label} ({n})")
            }
        };
        let current = plan.tasks.iter().find(|t| {
            t.source
                .as_ref()
                .is_some_and(|s| s.file == file && s.key == key)
        });
        let id = if let Some(existing) = current {
            existing.id
        } else {
            let slot = result.add()?;
            task.id = slot.id;
            task.source = Some(Origin {
                file: file.into(),
                line,
                key,
            });
            if let Some(previous) = previous_gate {
                task.needs.push(by_line[&previous]);
            }
            *slot = task;
            edges.push((slot.id, depends));
            slot.id
        };
        by_line.insert(line, id);
        if let Some(code) = unique {
            indices.insert(code, id);
        }
    }
    for (id, deps) in edges {
        let task = result.task_mut(id)?;
        let mut missing = Vec::new();
        for reference in REFERENCES.find_iter(&deps).map(|m| m.as_str()) {
            match indices.get(reference) {
                Some(id) if !task.needs.contains(id) => task.needs.push(*id),
                None => missing.push(reference),
                _ => {}
            }
        }
        if !missing.is_empty() {
            task.hold = format!("Check prerequisites in {file} · {}", missing.join(", "));
        } else if task.needs.is_empty()
            && !matches!(deps.trim().trim_end_matches('.'), "" | "none" | "None")
        {
            task.hold = format!("Check prerequisites · {deps}");
        }
    }
    result.order()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gated_roadmaps_keep_evidence_and_use_the_existing_predecessor() {
        let text = "# Release\n| Gate | Deliverable | Evidence required to advance |\n|---|:---|---:|\n| G0 · Build | Package the app | Compare digests |\n| G1 · Test | Verify the app | [Test log](proof.md) |\n\n|Name|Value|Other|\n|---|---|---|\n|Other|Table|Ignored|";
        let mut plan = Plan::default();
        plan.add().unwrap().title = "Unrelated".into();
        let first = parse(
            text.lines().take(4).collect::<Vec<_>>().join("\n").as_str(),
            "ROADMAP.md",
            &plan,
        )
        .unwrap();
        let result = parse(text, "ROADMAP.md", &first).unwrap();
        assert_eq!(result.tasks.len(), 3);
        let task = result.task(3).unwrap();
        assert_eq!(task.goal, "Release");
        assert_eq!(task.needs, [2]);
        assert_eq!(task.source.as_ref().unwrap().line, 5);
        assert_eq!(task.brief, "Verify the app · Evidence · Test log");
        assert_eq!(parse(text, "ROADMAP.md", &result).unwrap(), result);
    }

    #[test]
    fn reads_project_goals_and_forward_dependencies_without_replacing_edits() {
        let text = "# Heading\n## Build [targets](./x)\n- [ ] **T03 Ship.** Build. **Accept:** proof. **Depends:** T02.\n~~~\n- [x] fake\n~~~\n- [X] **T02 Prepare.**\n* [ ] **T04 Test.** **Depends:** T99.";
        let mut result = parse(text, "team/app/TASKS.md", &Plan::default()).unwrap();
        assert_eq!(result.tasks.len(), 3);
        let first = result.task(1).unwrap();
        assert_eq!(first.project, "team/app");
        assert_eq!(first.goal, "Build targets");
        assert_eq!(first.title, "T03 Ship");
        assert_eq!(first.brief, "Build. Accept: proof.");
        assert_eq!(first.needs, [2]);
        assert_eq!(result.task(2).unwrap().stage, Stage::Done);
        assert!(result.task(3).unwrap().hold.contains("T99"));
        result.task_mut(1).unwrap().title = "Local edit".into();
        assert_eq!(parse(text, "team/app/TASKS.md", &result).unwrap(), result);
        assert_eq!(
            parse(text, "other/TASKS.md", &result).unwrap().tasks.len(),
            6
        );
    }
}

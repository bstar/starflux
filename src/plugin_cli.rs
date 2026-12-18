//! `starflux plugin …`: list installed plugins and fetch new versions of the
//! ones installed from Git, through the automation API. See docs/plugins.md.
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

const USAGE: &str = "Usage:
  starflux plugin list [--json]
  starflux plugin update ID… [--reference REF]
  starflux plugin update --all

update fetches each plugin's saved Git reference (or REF) again. A plugin
whose files changed is installed as a new version and left disabled until
you review and enable it in the Plugins menu; jobs already running keep
their files. A plugin with no changes stays as it is.";

pub fn run(args: &[String]) -> Result<()> {
    let (verb, rest) = args
        .split_first()
        .map_or(("help", &[][..]), |(v, r)| (v.as_str(), r));
    match verb {
        "list" => list(rest),
        "update" => update(rest),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("Unknown plugin command: {}\n\n{USAGE}", verb.escape_debug()),
    }
}

fn plugins() -> Result<Value> {
    crate::automation::call("plugins.list", json!({}))
}

fn list(args: &[String]) -> Result<()> {
    let json = match args {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => bail!("{USAGE}"),
    };
    let listed = plugins()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&listed["plugins"])?);
        return Ok(());
    }
    for plugin in listed["plugins"].as_array().into_iter().flatten() {
        println!("{}", describe(plugin));
    }
    Ok(())
}

/// One line about a plugin: its ID, state and where it comes from.
fn describe(plugin: &Value) -> String {
    let state = if plugin["enabled"] == true {
        "enabled"
    } else if plugin["configured_enabled"] == true || plugin["approved"] == false {
        "needs review"
    } else {
        "disabled"
    };
    let source = match plugin["managed"].as_object() {
        Some(managed) => format!(
            "{} {} ({})",
            managed["repository"].as_str().unwrap_or_default(),
            managed["reference"].as_str().unwrap_or_default(),
            managed["commit"]
                .as_str()
                .unwrap_or_default()
                .get(..12)
                .unwrap_or_default()
        ),
        None => format!("linked {}", plugin["path"].as_str().unwrap_or_default()),
    };
    let mut line = format!(
        "{}\t{state}\t{source}",
        plugin["id"].as_str().unwrap_or_default()
    );
    if let Some(warning) = plugin["warning"].as_str() {
        line.push_str(&format!("\t{warning}"));
    }
    line
}

fn update(args: &[String]) -> Result<()> {
    let mut ids = Vec::new();
    let mut reference = None;
    let mut all = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--all" => all = true,
            "--reference" => {
                reference = Some(args.next().cloned().ok_or_else(|| {
                    anyhow::anyhow!("--reference needs a Git reference\n\n{USAGE}")
                })?)
            }
            flag if flag.starts_with("--") => bail!("Unknown option {flag}\n\n{USAGE}"),
            id => ids.push(id.to_owned()),
        }
    }
    ensure!(
        all != !ids.is_empty(),
        "Name plugins to update, or --all\n\n{USAGE}"
    );
    ensure!(
        !all || reference.is_none(),
        "--reference applies to named plugins, not --all"
    );
    if all {
        ids = plugins()?["plugins"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["managed"].is_object())
            .filter_map(|p| p["id"].as_str().map(str::to_owned))
            .collect();
        if ids.is_empty() {
            println!("No plugins are installed from Git");
            return Ok(());
        }
    }
    let mut failed = 0;
    for id in &ids {
        // Each update changes the registry's revision; read it afresh.
        let revision = plugins()?["revision"].clone();
        let mut params = json!({"plugin":id,"expected_revision":revision});
        if let Some(reference) = &reference {
            params["reference"] = json!(reference);
        }
        match crate::automation::call("plugins.update", params) {
            Ok(result) if result["unchanged"] == true => println!("{id}: already up to date"),
            Ok(_) => println!(
                "{id}: new version installed, disabled until you review it in the Plugins menu"
            ),
            Err(error) => {
                failed += 1;
                eprintln!("{id}: {error:#}");
            }
        }
    }
    ensure!(failed == 0, "{failed} of {} updates failed", ids.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plugin_lines_name_the_state_and_source() {
        let managed = json!({"id":"flow","enabled":false,"configured_enabled":false,"approved":false,
            "managed":{"repository":"https://example.com/flow.git","reference":"main","commit":"0123456789abcdef"}});
        assert_eq!(
            describe(&managed),
            "flow\tneeds review\thttps://example.com/flow.git main (0123456789ab)"
        );
        let linked = json!({"id":"local","enabled":true,"path":"/src/local","managed":null});
        assert_eq!(describe(&linked), "local\tenabled\tlinked /src/local");
        assert!(update(&[]).is_err());
        assert!(update(&["--all".into(), "flow".into()]).is_err());
        assert!(update(&["--all".into(), "--reference".into(), "v2".into()]).is_err());
    }
}

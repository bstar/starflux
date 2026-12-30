//! Normal workspace adapter for retained native sources. Existing external
//! owners keep their backend; every native operation carries a durable epoch.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Pane {
    pub namespace: PathBuf,
    pub binding: crate::native_protocol::Binding,
    #[serde(default)]
    pub previous: Option<crate::native_protocol::Binding>,
}
impl Pane {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.namespace.is_absolute(),
            "Native source namespace must be absolute"
        );
        #[cfg(target_os = "linux")]
        {
            self.binding.validate()?;
            if let Some(previous) = &self.previous {
                previous.validate()?;
                ensure!(
                    previous.project == self.binding.project && previous.pane == self.binding.pane,
                    "Previous native reference belongs to another slot"
                );
            }
        }
        #[cfg(not(target_os = "linux"))]
        ensure!(
            self.binding.version == 1 && self.binding.pane < 32,
            "Unsupported native source reference"
        );
        Ok(())
    }
}
pub fn reference(config: &crate::runtime::Config, pane: usize) -> Result<Option<Pane>> {
    let path = crate::project_state::data_path().join(format!("{}.model.json", config.workspace));
    let state: Value = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let reference = match state.get("native_sources") {
        None => None,
        Some(Value::Object(sources)) => sources
            .get(&pane.to_string())
            .map(|value| serde_json::from_value::<Pane>(value.clone()))
            .transpose()?,
        Some(_) => anyhow::bail!("Invalid native source ownership map"),
    };
    if let Some(r) = &reference {
        // A plugin pane is itself a native terminal, so a plugin owner is not
        // a conflict; an external or adopted terminal is.
        ensure!(
            !config.externally_owned(pane) && config.adopted_terminal(pane).is_none(),
            "Native pane has conflicting backend ownership"
        );
        r.validate()?;
        ensure!(
            state["terminal_epochs"][pane.to_string()] == r.binding.terminal_epoch,
            "Native pane epoch changed"
        );
        ensure!(
            r.binding.project == config.workspace && r.binding.pane == pane,
            "Native reference belongs to another project or pane"
        );
    }
    Ok(reference)
}
pub fn command(config: &crate::runtime::Config, pane: usize, role: &str) -> Command {
    if config.remote(pane) {
        Command::new("false")
    } else {
        let mut c = Command::new("/proc/self/exe");
        c.arg(role);
        c
    }
}
pub fn rpc(config: &crate::runtime::Config, pane: usize, request: Value) -> Result<Value> {
    let bytes = serde_json::to_vec(&request)?;
    ensure!(
        bytes.len() <= 2 * 1024 * 1024,
        "Native request exceeds limit"
    );
    use std::{
        io::{Seek, SeekFrom},
        time::{Duration, Instant},
    };
    // A local read-only inspection is answered in this process: the broker
    // connection is bounded by its own timeouts, and spawning this binary for
    // every periodic health check was most of an idle controller's CPU.
    // Inputs, launches, transfers and remote panes keep the isolated helper.
    #[cfg(target_os = "linux")]
    if !config.remote(pane) && request["op"] == "call" && request["action"] == "inspect" {
        return dispatch(request);
    }
    let mut output = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    let mut child = command(config, pane, "--native-pane-rpc")
        .stdin(Stdio::piped())
        .stdout(output.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()?;
    let input = child
        .stdin
        .take()
        .context("Native control input unavailable")?;
    let send = std::thread::spawn(move || {
        let mut input = input;
        input.write_all(&bytes)
    });
    let began = Instant::now();
    let status = loop {
        if output.metadata()?.len() > 4 * 1024 * 1024
            || errors.metadata()?.len() > 65536
            || began.elapsed() > Duration::from_secs(20)
        {
            let _ = child.kill();
            let _ = child.wait();
            let _ = send.join();
            anyhow::bail!(
                "Native control exceeded its output/time limit; delivery may be unknown and was not replayed"
            );
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    send.join()
        .map_err(|_| anyhow::anyhow!("Native request writer failed"))??;
    ensure!(
        output.metadata()?.len() <= 4 * 1024 * 1024 && errors.metadata()?.len() <= 65536,
        "Native control output exceeds limit"
    );
    output.seek(SeekFrom::Start(0))?;
    errors.seek(SeekFrom::Start(0))?;
    let mut stdout = Vec::new();
    let mut stderr = String::new();
    output.take(4 * 1024 * 1024 + 1).read_to_end(&mut stdout)?;
    errors.take(65537).read_to_string(&mut stderr)?;
    ensure!(status.success(), "Native control: {}", stderr.trim());
    Ok(serde_json::from_slice(&stdout)?)
}
#[cfg(target_os = "linux")]
fn namespace() -> Result<PathBuf> {
    Ok(crate::project_state::data_root()?
        .parent()
        .context("Native data namespace unavailable")?
        .to_owned())
}
#[cfg(target_os = "linux")]
pub fn run_rpc() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 2 * 1024 * 1024,
        "Native request exceeds limit"
    );
    let request: Value = serde_json::from_slice(&bytes)?;
    let result = dispatch(request)?;
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
#[cfg(target_os = "linux")]
fn same_launch_intent(
    a: &crate::native_protocol::Binding,
    b: &crate::native_protocol::Binding,
) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.source = None;
    b.source = None;
    a == b
}
#[cfg(target_os = "linux")]
fn check_pending_slot(target: &Pane) -> Result<()> {
    let expected = &target.binding;
    let saved = crate::source_broker::service::read_slot(
        &target.namespace,
        &expected.project,
        expected.pane,
    )?
    .context("Native pending slot disappeared")?;
    ensure!(
        if expected.source.is_some() {
            saved == *expected
        } else {
            same_launch_intent(&saved, expected)
        },
        "Native pending slot changed"
    );
    Ok(())
}
#[cfg(target_os = "linux")]
fn dispatch(request: Value) -> Result<Value> {
    use crate::source_broker::{self, service};
    match request["op"].as_str().context("Missing native operation")? {
        "launch-defaults" => {
            let home = std::env::home_dir().context("Remote home unavailable")?;
            let value = request["directory"].as_str().unwrap_or("~");
            let directory = if value == "~" {
                home.clone()
            } else if let Some(path) = value.strip_prefix("~/") {
                home.join(path)
            } else {
                PathBuf::from(value)
            };
            ensure!(
                directory.is_absolute(),
                "Native project directory must be absolute"
            );
            Ok(
                json!({"directory":directory,"shell":std::env::var("SHELL").unwrap_or_else(|_|"/bin/bash".into())}),
            )
        }
        "discover" => {
            let data = namespace()?;
            let handle = service::ensure(&data, Path::new("/proc/self/exe"))?;
            let hello = handle.connect()?.call(source_broker::Action::Hello)?;
            ensure!(
                hello["capabilities"].as_array().is_some_and(|c| [
                    "screen-history-v1",
                    "guarded-input-v1"
                ]
                .iter()
                .all(|required| c.iter().any(|v| v == required))),
                "Existing native owner cannot serve workspace adapters; kept running"
            );
            let previous = if let (Some(project), Some(pane)) =
                (request["project"].as_str(), request["pane"].as_u64())
            {
                service::read_slot(&data, project, usize::try_from(pane)?)?
            } else {
                None
            };
            Ok(json!({"namespace":data,"owner":handle.owner,"previous":previous}))
        }
        "open" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            let launch: source_broker::Launch = serde_json::from_value(request["launch"].clone())?;
            let handle = service::existing(&target.namespace, &target.binding.owner)?;
            ensure!(
                launch.id == target.binding.source_id
                    && launch.epoch == target.binding.source_epoch
                    && launch.digest()? == target.binding.launch_digest,
                "Native launch does not match recorded intent"
            );
            let record = handle.open_slot(
                &target.binding.project,
                target.binding.pane,
                &target.binding.terminal_epoch,
                &launch,
                target.previous.as_ref(),
            )?;
            Ok(serde_json::to_value(Pane {
                namespace: target.namespace,
                binding: record,
                previous: None,
            })?)
        }
        "resolve-pending" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            let expected = &target.binding;
            ensure!(expected.source.is_none(), "Native source is already known");
            check_pending_slot(&target)?;
            if source_broker::retirement::owner_dead(&expected.owner)? {
                source_broker::retirement::verify(&target.namespace, expected)?;
                return Ok(json!({"sealed":true,"owner_lost":true}));
            }
            // Preserve discovery-only recovery with older owners: a lost Open
            // reply can already have a known retained source and needs no fence.
            if let Ok(record) = service::reattach_slot(
                &target.namespace,
                &expected.project,
                expected.pane,
                &expected.terminal_epoch,
            ) {
                ensure!(
                    same_launch_intent(&record, expected),
                    "Native pending intent changed during discovery"
                );
                return Ok(
                    json!({"sealed":false,"target":Pane{namespace:target.namespace,binding:record,previous:None}}),
                );
            }
            let handle = service::existing(&target.namespace, &expected.owner)?;
            let mut connection = handle.connect()?;
            let hello = connection.call(source_broker::Action::Hello)?;
            ensure!(
                hello["capabilities"]
                    .as_array()
                    .is_some_and(|caps| caps.iter().any(|cap| cap == "launch-fence-v1")),
                "Existing owner cannot cancel an unstarted launch safely"
            );
            let resolved = connection.call(source_broker::Action::ResolveLaunch {
                id: expected.source_id.clone(),
                epoch: expected.source_epoch.clone(),
                digest: expected.launch_digest.clone(),
                seal: true,
            })?;
            ensure!(
                service::read_slot(&target.namespace, &expected.project, expected.pane)?.as_ref()
                    == Some(expected),
                "Native pending slot changed during discovery"
            );
            if resolved["status"] == "sealed" {
                return Ok(json!({"sealed":true}));
            }
            ensure!(
                resolved["status"] == "ready",
                "Native launch is still opening or has an uncertain outcome; no replacement launched"
            );
            let record = service::reattach_slot(
                &target.namespace,
                &expected.project,
                expected.pane,
                &expected.terminal_epoch,
            )?;
            ensure!(
                same_launch_intent(&record, expected),
                "Native pending intent changed during discovery"
            );
            Ok(
                json!({"sealed":false,"target":Pane{namespace:target.namespace,binding:record,previous:None}}),
            )
        }
        "replacement-owner" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            check_pending_slot(&target)?;
            source_broker::retirement::verify(&target.namespace, &target.binding)?;
            let previous = service::read_slot(
                &target.namespace,
                &target.binding.project,
                target.binding.pane,
            )?
            .context("Native slot disappeared")?;
            ensure!(
                same_launch_intent(&previous, &target.binding),
                "Native slot intent changed"
            );
            source_broker::retirement::verify(&target.namespace, &previous)?;
            let handle = service::ensure(&target.namespace, Path::new("/proc/self/exe"))?;
            let hello = handle.connect()?.call(source_broker::Action::Hello)?;
            ensure!(
                hello["capabilities"].as_array().is_some_and(|caps| [
                    "retirement-tree-v1",
                    "retirement-record-v1"
                ]
                .iter()
                .all(|required| caps.iter().any(|cap| cap == required))),
                "Current owner cannot provide certified retirement; its existing sources were retained"
            );
            ensure!(
                service::read_slot(
                    &target.namespace,
                    &target.binding.project,
                    target.binding.pane
                )?
                .as_ref()
                    == Some(&previous),
                "Native slot changed during owner replacement"
            );
            Ok(json!({"owner":handle.owner,"previous":previous}))
        }
        "retire" => {
            use std::time::{Duration, Instant};
            ensure!(
                request["exited_only"].is_null() || request["exited_only"].is_boolean(),
                "Invalid native retirement mode"
            );
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            let expected = &target.binding;
            ensure!(
                service::read_slot(&target.namespace, &expected.project, expected.pane)?.as_ref()
                    == Some(expected),
                "Native slot changed before retirement"
            );
            if source_broker::retirement::owner_dead(&expected.owner)? {
                source_broker::retirement::verify(&target.namespace, expected)?;
                if request["exited_only"] == true {
                    return Ok(json!({"retired":false}));
                }
                return Ok(json!({"retired":true,"owner_lost":true}));
            }
            let source = expected
                .source
                .as_ref()
                .context("Native launch outcome is unknown; source was not replaced or replayed")?;
            let handle = service::existing(&target.namespace, &expected.owner)?;
            let mut connection = handle.connect()?;
            let hello = connection.call(source_broker::Action::Hello)?;
            ensure!(
                hello["capabilities"].as_array().is_some_and(|caps| [
                    "retirement-eof-v1",
                    "retirement-tree-v1"
                ]
                .iter()
                .all(|required| caps.iter().any(|cap| cap == required))),
                "Existing native owner lacks safe retirement support; its processes were left running"
            );
            let started = Instant::now();
            let mut close_sent = false;
            loop {
                let list = connection.call(source_broker::Action::List)?;
                let entries = list.as_array().context("Invalid native source listing")?;
                let info = entries
                    .iter()
                    .find(|info| info["source"]["id"] == source.id);
                if let Some(info) = info {
                    ensure!(
                        serde_json::from_value::<crate::native_protocol::Reference>(
                            info["source"].clone()
                        )? == *source,
                        "Native source identity changed before retirement"
                    );
                    ensure!(
                        info["exited"] != true || info["retirement_verified"] == true,
                        "Native supervisor was lost; descendants are unverified and the source was not replaced"
                    );
                    if request["exited_only"] == true
                        && (info["exited"] != true
                            || info["eof"] != true
                            || info["buffered_output"] != 0)
                    {
                        return Ok(json!({"retired":false}));
                    }
                    if !close_sent
                        && info["closing"] != true
                        && let Err(error) = connection.call(source_broker::Action::Close {
                            source: source.clone(),
                        })
                    {
                        // Natural exit or another already-authorized close
                        // can remove the source between List and Close.
                        // Only a fresh successful listing can resolve that
                        // race; a transport error never grants replacement.
                        let current = connection.call(source_broker::Action::List)?;
                        if current.as_array().is_none_or(|entries| {
                            entries.iter().any(|info| info["source"]["id"] == source.id)
                        }) {
                            return Err(error);
                        }
                    }
                    close_sent = true;
                } else {
                    ensure!(
                        crate::agent_state::boot_id()
                            .map(|id| id.to_string())
                            .as_deref()
                            != Some(source.boot.as_str())
                            || crate::agent_state::process_start(source.pid)
                                != Some(source.start_ticks),
                        "Native source disappeared but its process is still alive; not replaced"
                    );
                    ensure!(
                        service::read_slot(&target.namespace, &expected.project, expected.pane)?
                            .as_ref()
                            == Some(expected),
                        "Native slot changed during retirement"
                    );
                    return Ok(json!({"retired":true}));
                }
                ensure!(
                    started.elapsed() < Duration::from_secs(5),
                    "Native source is still closing; no replacement launched"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        "transfer" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            let expected = &target.binding;
            let project = request["project"]
                .as_str()
                .context("Missing destination project")?;
            let pane = request["pane"]
                .as_u64()
                .and_then(|pane| usize::try_from(pane).ok())
                .context("Missing destination pane")?;
            ensure!(
                service::read_slot(&target.namespace, &expected.project, expected.pane)?.as_ref()
                    == Some(expected),
                "Native slot changed before the move"
            );
            ensure!(
                !source_broker::retirement::owner_dead(&expected.owner)?,
                "Native owner is gone; recover the terminal before moving it"
            );
            let source = expected
                .source
                .as_ref()
                .context("Native launch outcome is unknown; the terminal cannot move")?;
            let handle = service::existing(&target.namespace, &expected.owner)?;
            let list = handle.connect()?.call(source_broker::Action::List)?;
            let live = list.as_array().is_some_and(|entries| {
                entries.iter().any(|info| {
                    info["source"]["id"] == source.id
                        && info["exited"] != true
                        && info["closing"] != true
                })
            });
            ensure!(live, "Native terminal has exited; it was not moved");
            let moved = service::transfer_slot(&target.namespace, expected, project, pane)?;
            Ok(serde_json::to_value(Pane {
                namespace: target.namespace,
                binding: moved,
                previous: None,
            })?)
        }
        "reattach" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            let record = reattach_when_opened(&target)?;
            ensure!(
                record.owner == target.binding.owner
                    && record.source_id == target.binding.source_id
                    && record.source_epoch == target.binding.source_epoch
                    && record.launch_digest == target.binding.launch_digest,
                "Native reference changed"
            );
            Ok(serde_json::to_value(Pane {
                namespace: target.namespace,
                binding: record,
                previous: None,
            })?)
        }
        "call" => {
            let target: Pane = serde_json::from_value(request["target"].clone())?;
            target.validate()?;
            if request["action"] == "inspect"
                && source_broker::retirement::owner_dead(&target.binding.owner)?
            {
                check_pending_slot(&target)?;
                let proof = source_broker::retirement::verify(&target.namespace, &target.binding);
                let verified = proof.is_ok();
                return Ok(
                    json!({"backend":"native","alive":false,"state":"disconnected","owner_lost":true,
                    "native_owner_recovery_available":verified,"native_pending_recovery_available":verified&&target.binding.source.is_none(),
                    "native_retirement_available":verified&&target.binding.source.is_some(),
                    "error":proof.err().map_or_else(||"Owner ended; supervisor tree retirement verified; recover explicitly".into(),|error|format!("{error:#}"))}),
                );
            }
            if target.binding.source.is_none() && request["action"] == "seal" {
                // Closing a terminal whose launch never reached the owner:
                // fence the launch so it can never start, then report whether
                // anything is left to retire.
                let expected = &target.binding;
                check_pending_slot(&target)?;
                let handle = service::existing(&target.namespace, &expected.owner)?;
                let mut connection = handle.connect()?;
                let status = connection.call(source_broker::Action::ResolveLaunch {
                    id: expected.source_id.clone(),
                    epoch: expected.source_epoch.clone(),
                    digest: expected.launch_digest.clone(),
                    seal: true,
                })?;
                return Ok(
                    json!({"never_started":status["status"] == "sealed","launch_status":status["status"]}),
                );
            }
            if target.binding.source.is_none() && request["action"] == "inspect" {
                let expected = &target.binding;
                check_pending_slot(&target)?;
                let handle = service::existing(&target.namespace, &expected.owner)?;
                let mut connection = handle.connect()?;
                let hello = connection.call(source_broker::Action::Hello)?;
                let supported = hello["capabilities"]
                    .as_array()
                    .is_some_and(|caps| caps.iter().any(|cap| cap == "launch-fence-v1"));
                if supported {
                    let status = connection.call(source_broker::Action::ResolveLaunch {
                        id: expected.source_id.clone(),
                        epoch: expected.source_epoch.clone(),
                        digest: expected.launch_digest.clone(),
                        seal: false,
                    })?;
                    if status["status"] != "ready" {
                        return Ok(
                            json!({"backend":"native","alive":false,"state":"unknown","native_retirement_available":false,
                            "native_pending_recovery_available":status["status"]=="not_started"||status["status"]=="sealed","launch_status":status["status"],"error":"Native launch is pending; explicit recovery never replays the saved command"}),
                        );
                    }
                }
            }
            let record = service::reattach_slot(
                &target.namespace,
                &target.binding.project,
                target.binding.pane,
                &target.binding.terminal_epoch,
            )?;
            ensure!(
                record.owner == target.binding.owner
                    && record.source_id == target.binding.source_id
                    && record.source_epoch == target.binding.source_epoch
                    && record.launch_digest == target.binding.launch_digest,
                "Native pane reference changed"
            );
            let handle = service::existing(&target.namespace, &record.owner)?;
            let source = record
                .source
                .context("Native launch outcome is unavailable")?;
            let action = request["action"]
                .as_str()
                .context("Missing native action")?;
            let mut connection = handle.connect()?;
            match action {
                "inspect" => {
                    let hello = connection.call(source_broker::Action::Hello)?;
                    let mut info = connection.call(source_broker::Action::Inspect {
                        source: source.clone(),
                    })?;
                    info["backend"] = json!("native");
                    info["native_retirement_available"] = json!(
                        hello["capabilities"].as_array().is_some_and(|caps| {
                            ["retirement-eof-v1", "retirement-tree-v1"]
                                .iter()
                                .all(|required| caps.iter().any(|cap| cap == required))
                        }) && (info["exited"] != true || info["retirement_verified"] == true)
                    );
                    info["pid"] = json!(source.pid);
                    info["pid_start_ticks"] = json!(source.start_ticks);
                    info["boot_id"] = json!(source.boot);
                    info["state"] = json!(if info["alive"] == true {
                        "unknown"
                    } else {
                        "stopped"
                    });
                    let mut agent = None;
                    if info["alive"] == true {
                        let reported = info["program_status"]["family"].as_str();
                        let observed = source_broker::process::inspect(&source, reported)?;
                        info["command"] = json!(observed.command);
                        info["cwd"] = json!(observed.cwd);
                        info["agent"] = json!(observed.agent.as_ref().map(|a| &a.family));
                        info["agent_pid"] = json!(observed.agent.as_ref().map(|a| a.pid));
                        info["agent_start_ticks"] =
                            json!(observed.agent.as_ref().map(|a| a.start_ticks));
                        // The command the agent itself gave for resuming it.
                        if let Some(agent) = &observed.agent
                            && let Some(record) =
                                info["program_resume"].as_array().and_then(|records| {
                                    records.iter().find(|record| {
                                        record["pid"].as_u64() == Some(u64::from(agent.pid))
                                            && record["start_ticks"].as_u64()
                                                == Some(agent.start_ticks)
                                    })
                                })
                        {
                            info["resume_command"] =
                                json!({"argv":record["argv"],"cwd":record["cwd"]});
                        }
                        agent = observed.agent;
                    }
                    info["output_fingerprint"] =
                        json!(format!("native:{}:{}", source.id, info["revision"]));
                    if info["agent"].is_string() || request["include_screen"] == true {
                        let mut screen = connection.call(source_broker::Action::Screen {
                            source: source.clone(),
                            history: 0,
                        })?;
                        if let Some(agent) = &agent {
                            let titled = |screen: &Value, info: &Value| {
                                crate::activity::titled_state(
                                    crate::activity::screen_state(
                                        screen["text"].as_str().unwrap_or_default(),
                                    ),
                                    info["terminal_metadata"]["title"]
                                        .as_str()
                                        .unwrap_or_default(),
                                )
                            };
                            let mut state = titled(&screen, &info);
                            // A turn ends only when the screen agrees a few reads
                            // running: between tool calls Claude Code redraws
                            // briefly without its busy line.
                            if matches!(state, "idle" | "background")
                                && working_sources().contains(&source.id)
                            {
                                for _ in 0..IDLE_CONFIRMATIONS {
                                    std::thread::sleep(IDLE_RECHECK);
                                    screen = connection.call(source_broker::Action::Screen {
                                        source: source.clone(),
                                        history: 0,
                                    })?;
                                    let latest =
                                        connection.call(source_broker::Action::Inspect {
                                            source: source.clone(),
                                        })?;
                                    state = titled(&screen, &latest);
                                    if state == "working" {
                                        break;
                                    }
                                }
                            }
                            if state == "working" {
                                working_sources().insert(source.id.clone());
                            } else {
                                working_sources().remove(&source.id);
                            }
                            info["state"] = json!(if state == "background"
                                && !source_broker::process::has_background_job(agent)
                            {
                                "idle"
                            } else {
                                state
                            });
                        }
                        info["saved_screen"] = screen["screen"].clone();
                    }
                    // A program in front that reports its status is believed
                    // over what its screen looks like.
                    if info["alive"] == true
                        && agent.is_some()
                        && info["program_status"]["foreground"] == true
                        && let Some(state) = info["program_status"]["lifecycle"].as_str()
                    {
                        if state == "working" {
                            working_sources().insert(source.id.clone());
                        } else {
                            working_sources().remove(&source.id);
                        }
                        info["state"] = json!(state);
                        info["program_reported"] = json!(true);
                    }
                    Ok(info)
                }
                "screen" => connection.call(source_broker::Action::Screen { source, history: 0 }),
                "history" => connection.call(source_broker::Action::Screen {
                    source,
                    history: 1000,
                }),
                "guarded-input" => connection.call(source_broker::Action::GuardedInput {
                    source,
                    data: request["data"]
                        .as_str()
                        .context("Missing native input")?
                        .into(),
                    agent: serde_json::from_value(request["agent"].clone())?,
                }),
                "input" => connection.call(source_broker::Action::Input {
                    source,
                    data: request["data"]
                        .as_str()
                        .context("Missing native input")?
                        .into(),
                }),
                "resize" => connection.call(source_broker::Action::Resize {
                    source,
                    size: serde_json::from_value(request["size"].clone())?,
                }),
                "stop" => connection.call(source_broker::Action::Close { source }),
                "clear-history" => {
                    let hello = connection.call(source_broker::Action::Hello)?;
                    ensure!(
                        hello["capabilities"]
                            .as_array()
                            .is_some_and(|caps| caps.iter().any(|cap| cap == "clear-history-v1")),
                        "This terminal's owner predates clearing history; it can clear once the owner restarts"
                    );
                    connection.call(source_broker::Action::ClearHistory { source })
                }
                _ => anyhow::bail!("Native action is not implemented: {action}"),
            }
        }
        _ => anyhow::bail!("Unknown native operation"),
    }
}
#[cfg(not(target_os = "linux"))]
pub fn run_rpc() -> Result<()> {
    anyhow::bail!("The native source owner requires Linux")
}

#[cfg(target_os = "linux")]
#[path = "starport/themes.rs"]
mod themes;

// Use PORT's prompt editor inside the retained PTY. Keep explicit commands
// and login shells on hosts without PORT preferences unchanged.
#[cfg(target_os = "linux")]
fn starport_shell(shell: String, saved: Option<&str>) -> Vec<String> {
    let login = || vec![shell.clone(), "-l".into()];
    let (Some(saved), Some(rc), Some(ble), Some(fzf)) = (
        saved,
        option_env!("STARFLUX_PORT_RC"),
        option_env!("STARFLUX_PORT_BLE"),
        option_env!("STARFLUX_PORT_FZF"),
    ) else {
        return login();
    };
    if !Path::new(&shell).ends_with("bash")
        || !Path::new(rc).is_file()
        || !Path::new(ble).join("ble.sh").is_file()
    {
        return login();
    }
    let mut lines = saved.lines();
    let name = lines.next().unwrap_or_default().trim();
    if name == "off" {
        return login();
    }
    let name = themes::all()
        .find(|t| t.name == name)
        .map_or(themes::DEFAULT, |t| t.name);
    let mode = themes::Mode::parse(lines.next().unwrap_or_default());
    with_environment(
        vec![shell, "--rcfile".into(), rc.into(), "-i".into()],
        vec![
            format!("STARPORT_BLESH={ble}"),
            format!("STARPORT_FZF={fzf}"),
            format!("STARPORT_THEME={name}"),
            format!("STARPORT_COLOR={}", mode.label().to_lowercase()),
            format!("STARPORT_PRESETS={}", themes::shell_presets(mode)),
        ],
    )
}

#[cfg(target_os = "linux")]
fn launch_spec(
    config: &crate::runtime::Config,
    pane: usize,
    agent: Option<&str>,
) -> Result<crate::source_broker::Launch> {
    let theme = crate::settings::Settings::appearance()?;
    let rgb = |text: &str| -> [u8; 3] {
        std::array::from_fn(|i| {
            u8::from_str_radix(text.get(1 + i * 2..3 + i * 2).unwrap_or("00"), 16).unwrap_or(0)
        })
    };
    let argv = match agent {
        Some(command) if !config.remote(pane) => {
            crate::agent_hooks::with_local_session_hook(shell_words::split(command)?)
        }
        Some(command) => shell_words::split(command)?,
        None if !config.remote(pane) => starport_shell(
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into()),
            crate::font_frontend::starport_setting("theme").as_deref(),
        ),
        None => vec![
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into()),
            "-l".into(),
        ],
    };
    let directory = if config.remote(pane) {
        PathBuf::from(config.directory.as_deref().unwrap_or("~"))
    } else {
        config
            .session_directory()
            .map(PathBuf::from)
            .unwrap_or(std::env::current_dir()?)
    };
    let mut launch = crate::source_broker::Launch {
        id: uuid::Uuid::new_v4().to_string(),
        epoch: uuid::Uuid::new_v4().to_string(),
        argv,
        directory,
        size: crate::source_broker::Size {
            rows: 24,
            columns: 80,
            cell: [8, 16],
        },
        palette: crate::source_broker::Palette {
            foreground: rgb(&theme.fg),
            background: rgb(&theme.bg),
            ansi: std::array::from_fn(|i| {
                rgb(theme.ansi.get(i).map(String::as_str).unwrap_or(&theme.fg))
            }),
        },
    };
    // Resolve a host's home/default shell on that host, not on the controller.
    if config.remote(pane) {
        let resolved = rpc(
            config,
            pane,
            json!({"op":"launch-defaults","directory":config.directory,"shell":agent.is_none()}),
        )?;
        launch.directory = serde_json::from_value(resolved["directory"].clone())?;
        if agent.is_none() {
            launch.argv = vec![
                resolved["shell"]
                    .as_str()
                    .context("Remote shell unavailable")?
                    .into(),
                "-l".into(),
            ];
        }
    }
    Ok(launch)
}

/// Stop an idle terminal on the retired tmux backend and return the native
/// launch that continues it: the same shell and directory with its scrollback
/// replayed, or the same Claude conversation resumed.
#[cfg(target_os = "linux")]
fn migrate_legacy(
    config: &crate::runtime::Config,
    pane: usize,
    detached_only: bool,
) -> Result<Result<(Vec<String>, PathBuf), String>> {
    let mut request = config.request(pane, "migrate");
    request["detached_only"] = json!(detached_only);
    let reply = config.host_call(pane, &request)?;
    if reply["migrated"] != true {
        return Ok(Err(reply["reason"].as_str().unwrap_or("kept").into()));
    }
    Ok(Ok(migration_launch(config, pane, &reply)?))
}
/// A migration whose tmux session already ended but whose native terminal
/// has not opened yet.
#[cfg(target_os = "linux")]
fn pending_migration(
    config: &crate::runtime::Config,
    pane: usize,
) -> Result<Option<(Vec<String>, PathBuf)>> {
    let reply = config.host_call(pane, &config.request(pane, "migration_plan"))?;
    if reply["migrated"] != true {
        return Ok(None);
    }
    Ok(Some(migration_launch(config, pane, &reply)?))
}
#[cfg(target_os = "linux")]
fn migration_launch(
    config: &crate::runtime::Config,
    pane: usize,
    reply: &Value,
) -> Result<(Vec<String>, PathBuf)> {
    let shell: Vec<String> = serde_json::from_value(reply["shell"].clone())
        .ok()
        .filter(|argv: &Vec<String>| !argv.is_empty() && !argv.iter().any(|arg| arg == "-c"))
        .unwrap_or_else(|| {
            vec![
                std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into()),
                "-l".into(),
            ]
        });
    let continue_shell = format!("exec {}", shell_words::join(&shell));
    let script = if let Ok(claude) = serde_json::from_value::<Vec<String>>(reply["claude"].clone())
    {
        let claude = if config.remote(pane) {
            claude
        } else {
            crate::agent_hooks::with_local_session_hook(claude)
        };
        format!("{}; {continue_shell}", shell_words::join(&claude))
    } else {
        let history = reply["history"]
            .as_str()
            .context("Migrated history missing")?;
        let history = shell_words::quote(history);
        format!("cat -- {history}; rm -f -- {history}; {continue_shell}")
    };
    let directory = PathBuf::from(
        reply["cwd"]
            .as_str()
            .context("Migrated directory missing")?,
    );
    Ok((vec![shell[0].clone(), "-c".into(), script], directory))
}
/// Move every idle terminal still on a project's retired tmux server to a
/// native terminal. Busy terminals stay on tmux and are reported.
#[cfg(target_os = "linux")]
pub fn migrate_all(dry_run: bool) -> Result<Value> {
    let sockets = PathBuf::from(std::env::var_os("TMUX_TMPDIR").unwrap_or_else(|| "/tmp".into()))
        .join(format!("tmux-{}", unsafe { libc::getuid() }));
    let plans = PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| std::env::temp_dir().into()),
    )
    .join(format!("starflux-host-{}", unsafe { libc::getuid() }));
    let mut report = Vec::new();
    for config in crate::session_catalog::projects() {
        let planned = std::fs::read_dir(&plans).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    name.strip_prefix(&format!("migrated-{}-p", config.workspace))
                        .is_some_and(|rest| rest.ends_with(".json"))
                })
            })
        });
        if config.remote(0)
            || !planned
                && !sockets
                    .join(format!("starflux-{}", config.workspace))
                    .exists()
        {
            continue;
        }
        let state = match crate::project_state::ProjectState::load(&config) {
            Ok(state) => state,
            Err(error) => {
                report.push(json!({"project":config.workspace,"label":config.label,"result":format!("error: {error:#}")}));
                continue;
            }
        };
        for pane in state.terminal_ids() {
            let mut entry =
                json!({"project":config.workspace,"label":config.label,"pane":pane + 1});
            let outcome = (|| -> Result<String> {
                if reference(&config, pane)?.is_some()
                    || config.externally_owned(pane)
                    || config.adopted_terminal(pane).is_some()
                    || crate::plugin_panes::owner(&config, pane)?.is_some()
                {
                    return Ok("not on tmux".into());
                }
                Ok(match ensure_migration(&config, pane, dry_run)? {
                    Ok(()) if dry_run => "would migrate".into(),
                    Ok(()) => "migrated".into(),
                    Err(reason) => format!("stays on tmux: {reason}"),
                })
            })();
            entry["result"] = match outcome {
                Ok(result) => json!(result),
                Err(error) => json!(format!("error: {error:#}")),
            };
            report.push(entry);
        }
    }
    Ok(json!({"dry_run":dry_run,"terminals":report}))
}
#[cfg(target_os = "linux")]
fn ensure_migration(
    config: &crate::runtime::Config,
    pane: usize,
    dry_run: bool,
) -> Result<Result<(), String>> {
    let probe = config
        .command(pane, &config.request(pane, "inspect"), false)
        .output()?;
    ensure!(
        probe.status.success(),
        "Could not inspect the tmux terminal"
    );
    let info: Value = serde_json::from_slice(&probe.stdout)?;
    if info["state"] == "missing" {
        // A migration whose tmux session ended before its native terminal opened.
        if pending_migration(config, pane)?.is_none() {
            return Ok(Err("no tmux terminal".into()));
        }
        if dry_run {
            return Ok(Ok(()));
        }
        ensure!(
            ensure_with(config, pane, None)?,
            "Native terminal did not open"
        );
        return Ok(Ok(()));
    }
    if dry_run {
        let mut request = config.request(pane, "migrate");
        request["dry_run"] = json!(true);
        request["detached_only"] = json!(true);
        let reply = config.host_call(pane, &request)?;
        return Ok(if reply["ready"] == true {
            Ok(())
        } else {
            Err(reply["reason"].as_str().unwrap_or("kept").into())
        });
    }
    match migrate_legacy(config, pane, true)? {
        Ok(launch) => {
            ensure!(
                ensure_with(config, pane, Some(launch))?,
                "Native terminal did not open"
            );
            Ok(Ok(()))
        }
        Err(reason) => Ok(Err(reason)),
    }
}
#[cfg(not(target_os = "linux"))]
pub fn migrate_all(_: bool) -> Result<Value> {
    anyhow::bail!("Native terminals need Linux")
}
/// Desktop session variables a local terminal should see. The terminal owner
/// outlives the STAR/FLUX process that started it, so its own environment can
/// be stale or lack the desktop; each launch takes them from the process that
/// opens the terminal instead, as tmux refreshed them on attach.
const DESKTOP_ENVIRONMENT: [&str; 11] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "SWAYSOCK",
    "NIRI_SOCKET",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "DBUS_SESSION_BUS_ADDRESS",
    "SSH_AUTH_SOCK",
];
fn with_desktop_environment(
    config: &crate::runtime::Config,
    pane: usize,
    argv: Vec<String>,
) -> Vec<String> {
    if config.remote(pane) {
        return argv;
    }
    let value = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty() && !value.contains('\0'))
    };
    let assignments: Vec<String> = DESKTOP_ENVIRONMENT
        .iter()
        .chain(&SSH_LOGIN)
        .filter_map(|name| Some(format!("{name}={}", value(name)?)))
        .collect();
    // An owner started from an SSH login would otherwise mark every local
    // terminal as remote: agents then refuse clipboard images ("no image
    // over SSH") and other tools pick SSH behavior on the desktop.
    let unset: Vec<&str> = SSH_LOGIN
        .into_iter()
        .filter(|name| value(name).is_none())
        .collect();
    with_environment_changes(argv, &unset, assignments)
}
/// An SSH login's markers. A local terminal is over SSH only when the
/// process opening it is.
const SSH_LOGIN: [&str; 3] = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];
/// Agent hooks report status for exactly this project, pane and generation;
/// without these a native agent's status is guessed from its screen.
fn with_pane_identity(
    config: &crate::runtime::Config,
    pane: usize,
    epoch: &str,
    argv: Vec<String>,
) -> Vec<String> {
    let mut env = vec![
        format!("STARFLUX_WORKSPACE={}", config.workspace),
        format!("STARFLUX_PANE={}", pane + 1),
        format!("STARFLUX_PANE_EPOCH={epoch}"),
    ];
    if let Some((root, file)) = crate::folders::context_for(config) {
        env.push(format!("STARFLUX_FOLDER={}", root.display()));
        env.push(format!("STARFLUX_FOLDER_CONTEXT={}", file.display()));
    }
    with_environment_changes(argv, &["STARFLUX_FOLDER", "STARFLUX_FOLDER_CONTEXT"], env)
}
/// Run `argv` with extra `NAME=value` assignments, through one `env` call.
fn with_environment(argv: Vec<String>, assignments: Vec<String>) -> Vec<String> {
    with_environment_changes(argv, &[], assignments)
}
/// Run `argv` without the `unset` variables and with extra `NAME=value`
/// assignments, through one `env` call. `env` reads its `-u` options before
/// the first assignment, so unsets go first in an existing prefix.
fn with_environment_changes(
    argv: Vec<String>,
    unset: &[&str],
    assignments: Vec<String>,
) -> Vec<String> {
    if unset.is_empty() && assignments.is_empty() {
        return argv;
    }
    let mut argv = if argv
        .first()
        .is_some_and(|program| program == "/usr/bin/env")
    {
        argv
    } else {
        std::iter::once("/usr/bin/env".to_string())
            .chain(argv)
            .collect()
    };
    let mut at = 1;
    while at < argv.len() {
        if argv[at] == "-u" {
            at += 2;
        } else if argv[at].contains('=') {
            at += 1;
        } else {
            break;
        }
    }
    let at = at.min(argv.len());
    argv.splice(at..at, assignments);
    let options = unset
        .iter()
        .flat_map(|name| ["-u".to_string(), (*name).to_string()]);
    argv.splice(1..1, options);
    argv
}
#[cfg(target_os = "linux")]
fn pending_command(
    config: &crate::runtime::Config,
    state: &crate::project_state::ProjectState,
    pane: usize,
) -> Option<String> {
    if !state.terminal_launch_pending.contains(&pane) {
        return None;
    }
    state.terminal_commands.get(&pane).cloned().or_else(|| {
        let agents = state.agent_ids();
        let agent = agents
            .iter()
            .find(|id| config.canonical_pane(**id) == pane)?;
        let command = config.agent.as_ref()?;
        Some(if agents.first() == Some(agent) {
            command.clone()
        } else {
            crate::runtime::fresh_agent_command(command)
        })
    })
}
#[cfg(target_os = "linux")]
pub fn ensure_source(
    config: &crate::runtime::Config,
    pane: usize,
    _agent: Option<&str>,
) -> Result<bool> {
    ensure_with(config, pane, None)
}
/// Open a plugin's terminal as a native source running exactly `argv`.
#[cfg(target_os = "linux")]
pub fn open_command(
    config: &crate::runtime::Config,
    pane: usize,
    argv: Vec<String>,
    directory: PathBuf,
) -> Result<()> {
    ensure!(
        ensure_with(config, pane, Some((argv, directory)))?,
        "A backend already occupies this terminal slot; it was left unchanged"
    );
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub fn open_command(
    _: &crate::runtime::Config,
    _: usize,
    _: Vec<String>,
    _: PathBuf,
) -> Result<()> {
    anyhow::bail!("Native terminals need Linux")
}
/// Another frontend can still be opening a pending pane when this one
/// reattaches. Wait for that launch to finish instead of failing; a launch
/// that never resolves still reports its outcome as unavailable.
#[cfg(target_os = "linux")]
fn reattach_when_opened(target: &Pane) -> Result<crate::native_protocol::Binding> {
    use crate::source_broker::{self, service};
    let binding = &target.binding;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let error = match service::reattach_slot(
            &target.namespace,
            &binding.project,
            binding.pane,
            &binding.terminal_epoch,
        ) {
            Ok(record) => return Ok(record),
            Err(error) => error,
        };
        if binding.source.is_some() || std::time::Instant::now() >= deadline {
            return Err(error);
        }
        let pending = service::existing(&target.namespace, &binding.owner)
            .and_then(|handle| handle.connect())
            .and_then(|mut connection| {
                connection.call(source_broker::Action::ResolveLaunch {
                    id: binding.source_id.clone(),
                    epoch: binding.source_epoch.clone(),
                    digest: binding.launch_digest.clone(),
                    seal: false,
                })
            })
            .is_ok_and(|status| status["status"] == "opening" || status["status"] == "not_started");
        if !pending {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
/// Every STAR/FLUX terminal is a native source. A terminal that predates this
/// and still runs in tmux keeps that session until it ends.
#[cfg(target_os = "linux")]
fn ensure_with(
    config: &crate::runtime::Config,
    pane: usize,
    explicit: Option<(Vec<String>, PathBuf)>,
) -> Result<bool> {
    ensure_epoch(config, pane, explicit, None)
}

/// Detached assignment delivery must not initialize a newer occupant of a
/// recycled pane. The broker and desktop still share the one-shot claim.
#[cfg(target_os = "linux")]
pub(crate) fn ensure_planned(
    config: &crate::runtime::Config,
    pane: usize,
    epoch: &str,
) -> Result<()> {
    ensure!(
        ensure_epoch(config, pane, None, Some(epoch))?,
        "The terminal is owned by another backend"
    );
    let state = crate::project_state::ProjectState::load(config)?;
    ensure!(
        state.terminal_epochs.get(&pane).is_some_and(|e| e == epoch)
            && state
                .native_sources
                .get(&pane)
                .is_some_and(|p| p.binding.terminal_epoch == epoch && p.binding.source.is_some()),
        "Terminal launch is unconfirmed"
    );
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn ensure_planned(_: &crate::runtime::Config, _: usize, _: &str) -> Result<()> {
    anyhow::bail!("Native terminals need Linux")
}

#[cfg(target_os = "linux")]
fn ensure_epoch(
    config: &crate::runtime::Config,
    pane: usize,
    explicit: Option<(Vec<String>, PathBuf)>,
    planned: Option<&str>,
) -> Result<bool> {
    use crate::{
        native_protocol::{Binding, Identity},
        project_state::ProjectState,
    };
    if config.externally_owned(pane) || config.adopted_terminal(pane).is_some() {
        return Ok(false);
    }
    let plugin = crate::plugin_panes::owner(config, pane)?.is_some();
    if let Some(target) = reference(config, pane)? {
        ensure!(
            planned.is_none_or(|expected| expected == target.binding.terminal_epoch),
            "Assignment changed before reconnect"
        );
        let ready: Pane =
            serde_json::from_value(rpc(config, pane, json!({"op":"reattach","target":target}))?)?;
        let _lock = crate::project_sync::transaction(config)?;
        let mut state = ProjectState::load(config)?;
        ensure!(
            state.native_sources.get(&pane) == Some(&target),
            "Native pane changed during reconnect"
        );
        state.native_sources.insert(pane, ready);
        state.save(config)?;
        return Ok(true);
    }
    // Restoring a plugin's view never reruns its command.
    if plugin && explicit.is_none() {
        return Ok(false);
    }
    // A terminal from the retired tmux backend moves to a native terminal
    // once it is idle; until then (or once exited) it keeps its tmux session.
    let mut explicit = explicit;
    let mut probe = config.command(pane, &config.request(pane, "inspect"), false);
    let out = probe.output()?;
    ensure!(
        out.status.success(),
        "Could not verify existing backend; no native source launched"
    );
    let info: Value = serde_json::from_slice(&out.stdout)?;
    if info["state"] != "missing" {
        ensure!(
            planned.is_none(),
            "An existing backend occupies this terminal slot"
        );
        if explicit.is_some() {
            return Ok(false);
        }
        match migrate_legacy(config, pane, false)? {
            Ok(launch) => explicit = Some(launch),
            Err(_) => return Ok(false),
        }
    } else if explicit.is_none()
        && let Some(launch) = pending_migration(config, pane)?
    {
        explicit = Some(launch);
    }
    let migrating = explicit.is_some() && !plugin;
    // Select from shared pending metadata, not this frontend's launch hint.
    // Network/default-shell discovery stays outside the project transaction.
    let snapshot = ProjectState::load(config)?;
    let expected_epoch = snapshot.terminal_epochs.get(&pane).cloned();
    let requested = if explicit.is_none() {
        pending_command(config, &snapshot, pane)
    } else {
        None
    };
    ensure!(
        planned.is_none_or(|epoch| expected_epoch.as_deref() == Some(epoch)
            && requested.is_some()
            && explicit.is_none()),
        "Assignment changed before dispatch"
    );
    let mut wanted = launch_spec(config, pane, requested.as_deref())?;
    if requested.is_some()
        && !config.remote(pane)
        && let Some(directory) = snapshot.terminal_directories.get(&pane)
    {
        wanted.directory = PathBuf::from(directory);
    }
    if let Some((argv, directory)) = explicit {
        wanted.argv = argv;
        wanted.directory = directory;
    }
    wanted.argv = with_desktop_environment(config, pane, wanted.argv);
    let fallback = requested
        .as_ref()
        .map(|_| launch_spec(config, pane, None))
        .transpose()?
        .map(|mut launch| {
            launch.argv = with_desktop_environment(config, pane, launch.argv);
            launch
        });
    let discovered = rpc(
        config,
        pane,
        json!({"op":"discover","project":config.workspace,"pane":pane}),
    )?;
    let namespace: PathBuf = serde_json::from_value(discovered["namespace"].clone())?;
    let owner: Identity = serde_json::from_value(discovered["owner"].clone())?;
    let (target, launch) = {
        let _lock = crate::project_sync::transaction(config)?;
        let mut state = ProjectState::load(config)?;
        ensure!(
            state.terminal_ids().contains(&pane)
                && state.terminal_epochs.get(&pane) == expected_epoch.as_ref(),
            "Native terminal changed before launch"
        );
        if let Some(existing) = state.native_sources.get(&pane) {
            (existing.clone(), None)
        } else {
            ensure!(
                pending_command(config, &state, pane) == requested,
                "Native launch command changed during discovery; no source launched"
            );
            let epoch = state
                .terminal_epochs
                .entry(pane)
                .or_insert_with(|| uuid::Uuid::new_v4().to_string())
                .clone();
            let authorized = requested.is_some()
                && crate::cold_start::consume_launch(config, pane, Some(&epoch))?;
            ensure!(
                planned.is_none() || authorized,
                "Launch already claimed. Check the terminal owner"
            );
            let mut launch = if authorized {
                wanted
            } else {
                fallback.unwrap_or(wanted)
            };
            launch.argv = with_pane_identity(config, pane, &epoch, launch.argv);
            let target = Pane {
                namespace,
                previous: serde_json::from_value(discovered["previous"].clone())?,
                binding: Binding {
                    version: 1,
                    project: config.workspace.clone(),
                    pane,
                    terminal_epoch: epoch,
                    owner,
                    source_id: launch.id.clone(),
                    source_epoch: launch.epoch.clone(),
                    launch_digest: launch.digest()?,
                    source: None,
                },
            };
            state.native_sources.insert(pane, target.clone());
            state.terminal_launch_pending.retain(|id| *id != pane);
            state.save(config)?;
            (target, Some(launch))
        }
    };
    // Another frontend may have won while discovery was in progress. Inspect
    // its durable intent; never open a different command under its identity.
    let ready: Pane = if let Some(launch) = launch {
        serde_json::from_value(rpc(
            config,
            pane,
            json!({"op":"open","target":target,"launch":launch}),
        )?)?
    } else {
        serde_json::from_value(rpc(config, pane, json!({"op":"reattach","target":target}))?)?
    };
    let _lock = crate::project_sync::transaction(config)?;
    let mut state = ProjectState::load(config)?;
    ensure!(
        state
            .native_sources
            .get(&pane)
            .is_some_and(|current| current == &target || current == &ready),
        "Native source created but pane changed; source kept running"
    );
    state.native_sources.insert(pane, ready);
    state.save(config)?;
    if migrating {
        let _ = config.host_call(pane, &config.request(pane, "migration_done"));
    }
    Ok(true)
}
#[cfg(not(target_os = "linux"))]
pub fn ensure_source(_: &crate::runtime::Config, _: usize, _: Option<&str>) -> Result<bool> {
    Ok(false)
}
#[cfg(not(target_os = "linux"))]
pub fn restore_after_reboot(
    _: &crate::runtime::Config,
    _: usize,
    _: Option<&str>,
    _: impl FnOnce(crate::runtime::Config),
) -> Result<bool> {
    Ok(false)
}
/// Reopen local panes from an earlier boot, even after a shutdown without
/// notice. Only an exact shutdown record may substitute an agent for the
/// default shell. The callback lets the view attach before the agent delay.
#[cfg(target_os = "linux")]
pub fn restore_after_reboot(
    config: &crate::runtime::Config,
    pane: usize,
    epoch: Option<&str>,
    started: impl FnOnce(crate::runtime::Config),
) -> Result<bool> {
    use crate::source_broker::service;
    use std::os::unix::fs::OpenOptionsExt;
    if config.remote(pane) {
        return Ok(false);
    }
    let Some(target) = reference(config, pane)? else {
        return Ok(false);
    };
    let binding = &target.binding;
    let current = crate::agent_state::boot_id().context("Boot identity unavailable")?;
    if binding.terminal_epoch.as_str() != epoch.unwrap_or_default()
        || binding.owner.boot == current.to_string()
    {
        return Ok(false);
    }
    ensure!(target.namespace == namespace()?, "Native namespace changed");
    let (enabled, delay) = crate::settings::Settings::agent_restore()?;
    let command = if enabled {
        shutdown_command(config, pane, epoch, &target).unwrap_or_else(|error| {
            tracing::warn!("Cannot read agent resume, restoring a shell: {error:#}");
            None
        })
    } else {
        None
    };
    let turn = if command.is_some() {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(crate::project_state::data_root()?.join("agent-restore.lock"))?;
        file.lock()?;
        Some(file)
    } else {
        None
    };
    // Keep the note visible until the new generation is published. Otherwise
    // a second view could see a missing note and race the agent with a shell.
    // Publication precedes Open, so even a lost reply cannot replay a resume.
    let recovered = recover_with(config, pane, epoch, Some(&target), command)?;
    if turn.is_some() {
        let _ = service::forget_saved_agent(&target.namespace, &binding.source_id);
    }
    started(recovered);
    if turn.is_some() {
        std::thread::sleep(delay);
    }
    Ok(true)
}

#[cfg(target_os = "linux")]
fn shutdown_command(
    config: &crate::runtime::Config,
    pane: usize,
    epoch: Option<&str>,
    target: &Pane,
) -> Result<Option<(Vec<String>, PathBuf)>> {
    let binding = &target.binding;
    let Some(saved) =
        crate::source_broker::service::saved_agent(&target.namespace, &binding.source_id)?
    else {
        return Ok(None);
    };
    if saved.version != 1
        || saved.boot != binding.owner.boot
        || saved.source_epoch != binding.source_epoch
    {
        return Ok(None);
    }
    let command = match crate::agent_state::running_resume(
        config,
        pane,
        epoch,
        saved.pid,
        saved.start_ticks,
    )? {
        Some((argv, cwd)) => crate::program_resume::Command { argv, cwd },
        None => match saved.resume {
            Some(command) => command,
            None => return Ok(None),
        },
    };
    ensure!(command.valid(), "The saved resume command is invalid");
    let directory = match &command.cwd {
        // A program that ran somewhere that is gone is not brought back
        // somewhere else.
        Some(cwd) if !Path::new(cwd).is_dir() => return Ok(None),
        Some(cwd) => PathBuf::from(cwd),
        None => launch_spec(config, pane, None)?.directory,
    };
    Ok(Some((
        crate::agent_hooks::with_local_session_hook(command.argv),
        directory,
    )))
}
#[cfg(target_os = "linux")]
pub fn recover(
    original: &crate::runtime::Config,
    pane: usize,
    epoch: Option<&str>,
) -> Result<crate::runtime::Config> {
    recover_with(original, pane, epoch, None, None)
}
/// Manual recovery can retire a live source. Automatic recovery can only
/// replace the exact previous-boot binding, without ever sending Close.
#[cfg(target_os = "linux")]
fn recover_with(
    original: &crate::runtime::Config,
    pane: usize,
    epoch: Option<&str>,
    reboot: Option<&Pane>,
    command: Option<(Vec<String>, PathBuf)>,
) -> Result<crate::runtime::Config> {
    use crate::{native_protocol::Binding, project_state::ProjectState};
    let config_path =
        crate::project_state::data_root()?.join(format!("{}.json", original.workspace));
    let (config, mut target) = {
        let _lock = crate::project_sync::transaction(original)?;
        let config: crate::runtime::Config = serde_json::from_slice(&std::fs::read(&config_path)?)?;
        config.validate()?;
        let state = ProjectState::load(&config)?;
        ensure!(
            state.terminal_ids().contains(&pane)
                && state.terminal_epochs.get(&pane).map(String::as_str) == epoch,
            "Terminal changed; native recovery canceled"
        );
        ensure!(
            !config.externally_owned(pane)
                && config.adopted_terminal(pane).is_none()
                && crate::plugin_panes::owner(&config, pane)?.is_none(),
            "Native recovery cannot replace an externally owned terminal"
        );
        let target = reference(&config, pane)?.context("Native source reference unavailable")?;
        (config, target)
    };
    let _worktree = crate::worktrees::ensure_allowed(&config)?;
    let mut launch = launch_spec(&config, pane, None)?;
    if let Some((argv, directory)) = command {
        launch.argv = argv;
        launch.directory = directory;
    }
    // A recovered shell is a new launch: it takes the desktop session from
    // the STAR/FLUX process recovering it, as a first launch does.
    launch.argv = with_desktop_environment(&config, pane, launch.argv);
    let mut sealed = false;
    let mut owner_lost = false;
    if let Some(expected) = reboot {
        ensure!(
            !config.remote(pane) && &target == expected,
            "Native pane changed during reboot recovery"
        );
        ensure!(launch.directory.is_dir(), "Source directory is unavailable");
        // replacement-owner checks the slot and retirement evidence itself.
        owner_lost = true;
    } else if target.binding.source.is_none() {
        let resolved = rpc(
            &config,
            pane,
            json!({"op":"resolve-pending","target":target}),
        )?;
        sealed = resolved["sealed"] == true;
        owner_lost = resolved["owner_lost"] == true;
        if !sealed {
            let ready: Pane = serde_json::from_value(resolved["target"].clone())?;
            let _lock = crate::project_sync::transaction(&config)?;
            let mut state = ProjectState::load(&config)?;
            ensure!(
                state.native_sources.get(&pane) == Some(&target),
                "Native intent changed during recovery discovery"
            );
            state.native_sources.insert(pane, ready.clone());
            state.save(&config)?;
            target = ready;
        }
    }
    if !owner_lost && !sealed {
        let retired = rpc(&config, pane, json!({"op":"retire","target":target}))?;
        ensure!(retired["retired"] == true, "Native source is not retired");
        owner_lost = retired["owner_lost"] == true;
    }
    let (recovery_owner, previous) = if owner_lost {
        let result = rpc(
            &config,
            pane,
            json!({"op":"replacement-owner","target":target}),
        )?;
        (
            serde_json::from_value(result["owner"].clone())?,
            serde_json::from_value(result["previous"].clone())?,
        )
    } else {
        (target.binding.owner.clone(), target.binding.clone())
    };
    let pending = {
        let _lock = crate::project_sync::transaction(&config)?;
        let latest: crate::runtime::Config = serde_json::from_slice(&std::fs::read(&config_path)?)?;
        ensure!(
            serde_json::to_value(&latest)? == serde_json::to_value(&config)?,
            "Project changed during native recovery; no shell launched"
        );
        let mut state = ProjectState::load(&config)?;
        ensure!(
            state.terminal_ids().contains(&pane)
                && state.terminal_epochs.get(&pane).map(String::as_str) == epoch
                && state.native_sources.get(&pane) == Some(&target),
            "Terminal changed during native recovery; no shell launched"
        );
        let epoch = uuid::Uuid::new_v4().to_string();
        launch.argv = with_pane_identity(&config, pane, &epoch, std::mem::take(&mut launch.argv));
        let pending = Pane {
            namespace: target.namespace.clone(),
            previous: Some(previous),
            binding: Binding {
                version: 1,
                project: config.workspace.clone(),
                pane,
                terminal_epoch: epoch.clone(),
                owner: recovery_owner,
                source_id: launch.id.clone(),
                source_epoch: launch.epoch.clone(),
                launch_digest: launch.digest()?,
                source: None,
            },
        };
        crate::agent_state::preserve_conversation(
            &config,
            pane,
            state.terminal_epochs.get(&pane).map(String::as_str),
            &epoch,
        )?;
        state.terminal_epochs.insert(pane, epoch);
        state.native_sources.insert(pane, pending.clone());
        state.terminal_commands.remove(&pane);
        state.terminal_directories.remove(&pane);
        state.terminal_launch_pending.retain(|id| *id != pane);
        state.save(&config)?;
        pending
    };
    let ready: Pane = serde_json::from_value(rpc(
        &config,
        pane,
        json!({"op":"open","target":pending,"launch":launch}),
    )?)?;
    let _lock = crate::project_sync::transaction(&config)?;
    let mut state = ProjectState::load(&config)?;
    ensure!(
        state.native_sources.get(&pane) == Some(&pending),
        "Native recovery result changed; source retained without replay"
    );
    state.native_sources.insert(pane, ready);
    state.save(&config)?;
    Ok(config)
}

/// The most named keys one request may send.
pub const KEYS: usize = 32;
/// Names of the keys automation may send, as the documented key set.
pub const KEY_NAMES: &[&str] = &[
    "enter",
    "escape",
    "tab",
    "shift-tab",
    "backspace",
    "delete",
    "space",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "page-up",
    "page-down",
    "ctrl-c",
    "ctrl-d",
];
/// The bytes a named key sends, following the terminal's cursor-key mode.
pub fn key_bytes(name: &str, application_cursor: bool) -> Option<&'static [u8]> {
    let cursor = |normal: &'static [u8], application: &'static [u8]| {
        if application_cursor {
            application
        } else {
            normal
        }
    };
    Some(match name {
        "enter" => b"\r",
        "escape" => b"\x1b",
        "tab" => b"\t",
        "shift-tab" => b"\x1b[Z",
        "backspace" => b"\x7f",
        "delete" => b"\x1b[3~",
        "space" => b" ",
        "up" => cursor(b"\x1b[A", b"\x1bOA"),
        "down" => cursor(b"\x1b[B", b"\x1bOB"),
        "right" => cursor(b"\x1b[C", b"\x1bOC"),
        "left" => cursor(b"\x1b[D", b"\x1bOD"),
        "home" => cursor(b"\x1b[H", b"\x1bOH"),
        "end" => cursor(b"\x1b[F", b"\x1bOF"),
        "page-up" => b"\x1b[5~",
        "page-down" => b"\x1b[6~",
        "ctrl-c" => b"\x03",
        "ctrl-d" => b"\x04",
        _ => return None,
    })
}
pub fn call(
    config: &crate::runtime::Config,
    pane: usize,
    request: &Value,
) -> Result<Option<Value>> {
    use base64::Engine;
    let Some(target) = reference(config, pane)? else {
        return Ok(None);
    };
    let action = request["action"]
        .as_str()
        .context("Missing terminal action")?;
    let target =
        if matches!(action, "stop" | "terminate" | "reap") && target.binding.source.is_none() {
            // A launch that never started has no process to stop; seal it so
            // it never can, instead of failing the close or deletion.
            let sealed = rpc(
                config,
                pane,
                json!({"op":"call","target":target,"action":"seal"}),
            )?;
            if sealed["never_started"] == true {
                return Ok(Some(json!({"retired":true,"never_started":true})));
            }
            serde_json::from_value(rpc(config, pane, json!({"op":"reattach","target":target}))?)?
        } else {
            target
        };
    let mut native = json!({"op":"call","target":target,"action":action,"include_screen":request["include_screen"]});
    match action {
        "inspect" | "clear-history" => (),
        "history" | "capture" => {
            native["action"] = json!(if action == "history" {
                "history"
            } else {
                "screen"
            })
        }
        "stop" | "terminate" => {
            if request.get("expected_epoch").is_some() {
                ensure!(
                    request["expected_epoch"] == target.binding.terminal_epoch,
                    "Native terminal epoch changed before termination"
                );
            }
            if let Some(expected) = request["expected_pid"].as_u64() {
                let source = target
                    .binding
                    .source
                    .as_ref()
                    .context("Native process identity unavailable")?;
                ensure!(
                    expected == u64::from(source.pid)
                        && request["expected_start_ticks"] == source.start_ticks
                        && request["expected_boot_id"] == source.boot,
                    "Native termination identity changed"
                );
            }
            return Ok(Some(rpc(
                config,
                pane,
                json!({"op":"retire","target":target}),
            )?));
        }
        "paste" | "key" | "input" | "keys" => {
            let health = rpc(
                config,
                pane,
                json!({"op":"call","target":target,"action":"inspect"}),
            )?;
            if action == "input" || action == "keys" {
                ensure!(
                    request["expected_pid"] == health["pid"]
                        && request["expected_start_ticks"] == health["pid_start_ticks"]
                        && request["expected_boot_id"] == health["boot_id"]
                        && request["expected_agent_pid"] == health["agent_pid"]
                        && request["expected_agent_start_ticks"] == health["agent_start_ticks"],
                    "Native input identity changed"
                );
            }
            let bytes = if action == "keys" {
                let names = request["keys"].as_array().context("Missing native keys")?;
                ensure!(
                    !names.is_empty() && names.len() <= KEYS,
                    "Send between 1 and {KEYS} keys"
                );
                let application = health["input_modes"]["application_cursor"] == true;
                let mut bytes = Vec::new();
                for name in names {
                    let name = name.as_str().context("Key names are strings")?;
                    bytes.extend_from_slice(
                        key_bytes(name, application)
                            .with_context(|| format!("Unknown key: {}", name.escape_debug()))?,
                    );
                }
                bytes
            } else if action == "key" {
                match request["key"].as_str() {
                    Some("Enter") => vec![13],
                    Some("C-c") => vec![3],
                    Some("Escape") => vec![27],
                    _ => anyhow::bail!("Unsupported native key"),
                }
            } else {
                let text = request["text"].as_str().context("Missing native text")?;
                ensure!(text.len() <= 1024 * 1024, "Native paste exceeds 1 MiB");
                if action == "input" {
                    ensure!(
                        text.len() <= 32768
                            && !text
                                .chars()
                                .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
                        "Invalid native automation input"
                    );
                    ensure!(
                        !text.contains(['\n', '\t'])
                            || health["input_modes"]["bracketed_paste"] == true,
                        "Multiline input requires bracketed paste support"
                    );
                }
                let clean = if action == "paste" {
                    text.replace('\x1b', "")
                } else {
                    text.into()
                };
                let mut bytes =
                    if health["input_modes"]["bracketed_paste"] == true && !clean.is_empty() {
                        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
                    } else {
                        clean.into_bytes()
                    };
                if request["submit"] == true {
                    bytes.push(13);
                }
                bytes
            };
            native["action"] = json!(if action == "input" || action == "keys" {
                "guarded-input"
            } else {
                "input"
            });
            native["agent"] = if health["agent_pid"].is_number() {
                json!({"pid":health["agent_pid"],"start_ticks":health["agent_start_ticks"],"family":health["agent"]})
            } else {
                Value::Null
            };
            for chunk in bytes.chunks(1024 * 1024) {
                native["data"] = json!(base64::engine::general_purpose::STANDARD.encode(chunk));
                rpc(config, pane, native.clone())?;
            }
            return Ok(Some(
                json!({"delivered":true,"queued":true,"submitted":request["submit"]==true,"bytes":bytes.len(),"delivery":"queued","backend":"native"}),
            ));
        }
        "reap" => {
            let result = rpc(
                config,
                pane,
                json!({"op":"retire","target":target,"exited_only":true}),
            )?;
            return Ok(Some(json!({"reaped":result["retired"] == true})));
        }
        "restart" | "recover" => {
            anyhow::bail!("Native recovery requires a fresh explicit pane epoch")
        }
        "upload" => return Ok(None),
        _ => anyhow::bail!("Unsupported native terminal action: {action}"),
    }
    Ok(Some(rpc(config, pane, native)?))
}

pub fn metadata_command(
    config: &crate::runtime::Config,
    pane: usize,
    request: &Value,
) -> Option<Command> {
    use base64::Engine;
    if !matches!(
        request["action"].as_str(),
        Some("inspect" | "history" | "capture")
    ) {
        return None;
    }
    let target = match reference(config, pane) {
        Ok(Some(target)) => target,
        Ok(None) => return None,
        // A malformed native reference must never select a legacy backend.
        Err(_) => return Some(Command::new("false")),
    };
    let action = match request["action"].as_str() {
        Some("capture") => "screen",
        Some("history") => "history",
        _ => "inspect",
    };
    let payload = json!({"op":"call","target":target,"action":action,"include_screen":request["include_screen"],"output":request["action"]});
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&payload).ok()?);
    if config.remote(pane) {
        Some(Command::new("false"))
    } else {
        let mut c = command(config, pane, "--native-pane-query");
        c.arg(encoded);
        Some(c)
    }
}
#[cfg(target_os = "linux")]
pub fn run_query(encoded: &str) -> Result<()> {
    use base64::Engine;
    ensure!(
        encoded.len() <= 32768,
        "Native metadata request exceeds limit"
    );
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)?;
    let request: Value = serde_json::from_slice(&bytes)?;
    let output = request["output"].as_str().unwrap_or("inspect").to_owned();
    let result = dispatch(request)?;
    if output == "history" {
        std::io::stdout().write_all(
            &base64::engine::general_purpose::STANDARD.decode(
                result["history_base64"]
                    .as_str()
                    .context("Native history unavailable")?,
            )?,
        )?;
    } else if output == "capture" {
        print!("{}", result["text"].as_str().unwrap_or_default());
    } else {
        println!("{}", serde_json::to_string(&result)?);
    }
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub fn run_query(_: &str) -> Result<()> {
    anyhow::bail!("Native source owner requires Linux")
}

/// Further screen reads before a working agent is shown idle, and the wait
/// between them.
const IDLE_CONFIRMATIONS: usize = 2;
const IDLE_RECHECK: std::time::Duration = std::time::Duration::from_millis(100);
/// Native sources whose last inspection found a turn in progress.
fn working_sources() -> std::sync::MutexGuard<'static, std::collections::BTreeSet<String>> {
    static WORKING: std::sync::Mutex<std::collections::BTreeSet<String>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    WORKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn starport_default_shell() {
        let shell = |settings| super::starport_shell("bash".into(), settings);
        assert_eq!(shell(None), ["bash", "-l"]);
        assert_eq!(shell(Some("off")), ["bash", "-l"]);
        assert_eq!(
            super::starport_shell("fish".into(), Some("origin")),
            ["fish", "-l"]
        );
        if option_env!("STARFLUX_PORT_RC").is_some() {
            let argv = shell(Some("origin\nkaleidoscope"));
            assert!(argv.contains(&"STARPORT_COLOR=kaleidoscope".into()));
            assert!(argv.contains(&"STARPORT_THEME=origin".into()));
            assert!(argv.iter().all(|arg| arg.len() <= 4096));
            assert!(argv.ends_with(&["-i".into()]));
        }
    }

    #[test]
    fn every_documented_key_sends_fixed_bytes_in_the_terminal_cursor_mode() {
        for name in super::KEY_NAMES {
            assert!(super::key_bytes(name, false).is_some(), "{name}");
        }
        assert_eq!(super::key_bytes("up", false), Some(&b"\x1b[A"[..]));
        assert_eq!(super::key_bytes("up", true), Some(&b"\x1bOA"[..]));
        assert_eq!(super::key_bytes("enter", true), Some(&b"\r"[..]));
        assert_eq!(super::key_bytes("ctrl-z", false), None);
        assert_eq!(super::key_bytes("Enter", false), None);
    }
    #[test]
    fn launch_environment_uses_one_env_call_and_keeps_the_command() {
        let argv = |text: &str| text.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(
            super::with_environment(argv("bash -l"), argv("A=1")),
            argv("/usr/bin/env A=1 bash -l")
        );
        assert_eq!(
            super::with_environment(argv("/usr/bin/env D=:0 claude --x"), argv("P=2 E=3")),
            argv("/usr/bin/env D=:0 P=2 E=3 claude --x")
        );
        assert_eq!(super::with_environment(argv("bash"), vec![]), argv("bash"));
        // A stale SSH login is removed before any assignment, as env requires.
        assert_eq!(
            super::with_environment_changes(
                argv("/usr/bin/env -u X D=:0 claude"),
                &["SSH_TTY"],
                argv("P=2")
            ),
            argv("/usr/bin/env -u SSH_TTY -u X D=:0 P=2 claude")
        );
        assert_eq!(
            super::with_environment_changes(argv("bash"), &["SSH_CONNECTION"], vec![]),
            argv("/usr/bin/env -u SSH_CONNECTION bash")
        );
    }

    #[test]
    fn model_rejects_native_references_from_an_old_pane_or_host_boot() {
        use crate::native_protocol::{Binding, Identity, Reference};
        let boot = uuid::Uuid::new_v4().to_string();
        let epoch = uuid::Uuid::new_v4().to_string();
        let id = uuid::Uuid::new_v4().to_string();
        let source_epoch = uuid::Uuid::new_v4().to_string();
        let target = super::Pane {
            namespace: "/private/native-fixture".into(),
            previous: None,
            binding: Binding {
                version: 1,
                project: "fixture".into(),
                pane: 0,
                terminal_epoch: epoch.clone(),
                owner: Identity {
                    instance: uuid::Uuid::new_v4().to_string(),
                    boot: boot.clone(),
                    pid: 1234,
                    start_ticks: 1,
                },
                source_id: id.clone(),
                source_epoch: source_epoch.clone(),
                launch_digest: "ab".repeat(32),
                source: Some(Reference {
                    id,
                    epoch: source_epoch,
                    boot,
                    pid: 1235,
                    start_ticks: 2,
                }),
            },
        };
        let mut state = crate::project_state::ProjectState::default();
        state.terminal_epochs.insert(0, epoch);
        state.native_sources.insert(0, target.clone());
        state.validate().unwrap();
        state
            .native_sources
            .get_mut(&0)
            .unwrap()
            .binding
            .terminal_epoch = uuid::Uuid::new_v4().to_string();
        assert!(state.validate().is_err());
        state.native_sources.insert(0, target);
        state
            .native_sources
            .get_mut(&0)
            .unwrap()
            .binding
            .source
            .as_mut()
            .unwrap()
            .boot = uuid::Uuid::new_v4().to_string();
        assert!(state.validate().is_err());
    }
}

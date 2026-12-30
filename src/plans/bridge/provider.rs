//! One stdio app-server per managed native terminal. Server requests and
//! client responses use independent ID spaces. Only completed public items
//! enter the history, never deltas, raw tool results or reasoning.
use super::*;
use crossbeam_channel::{Receiver, Sender, bounded};
use std::process::{Child, ChildStdin};

enum Input {
    Native(String),
    Provider(Value),
    Closed,
}
fn lines(reader: impl Read, tx: Sender<Input>, native: bool) {
    let mut reader = BufReader::new(reader);
    loop {
        let mut text = String::new();
        if reader
            .by_ref()
            .take(8 * 1024 * 1024)
            .read_line(&mut text)
            .is_err()
            || !text.ends_with('\n')
        {
            break;
        }
        let input = if native {
            Input::Native(text.trim_end().into())
        } else if let Ok(v) = serde_json::from_str(&text) {
            Input::Provider(v)
        } else {
            break;
        };
        if tx.send(input).is_err() {
            return;
        }
    }
    if !native {
        let _ = tx.send(Input::Closed);
    }
}
fn send(pipe: &mut ChildStdin, v: Value) -> Result<()> {
    serde_json::to_writer(&mut *pipe, &v)?;
    pipe.write_all(b"\n")?;
    pipe.flush()?;
    Ok(())
}
struct Provider(Child);
impl Drop for Provider {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Question {
    id: Value,
    keys: Vec<String>,
    code: String,
}
struct Worker {
    row: Launch,
    ch: Channel,
    pipe: ChildStdin,
    input: Receiver<Input>,
    pending: Option<Question>,
    submitted: Option<(Value, String)>,
    starting: Option<(u64, Option<String>)>,
    revising: bool,
    last_grant: Option<Instant>,
    serial: u64,
    turn: String,
    deadline: Option<Instant>,
}
pub(super) fn serve(row: Launch) -> Result<()> {
    let config = row.folder.writable()?;
    let dir = folders::root(&config).context("No project folder")?;
    let tool = crate::plugin_panes::launcher()?;
    let args = json!(["--folder-mcp", dir, "--plan-session", row.session()]);
    let options = folders::codex_options(tool.to_str().context("Invalid controller")?, &args);
    println!("STAR/FLUX · Codex · Chat {}\n{}", row.pane + 1, row.prompt);
    let mut process = Provider(
        crate::host_env::command("codex")
            .args(options)
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Codex is unavailable on this host")?,
    );
    let ch = Channel::new(process.0.id())?;
    let pipe = process.0.stdin.take().context("Missing Codex input")?;
    let read = process.0.stdout.take().context("Missing Codex output")?;
    let (tx, input) = bounded(128);
    let provider = tx.clone();
    std::thread::spawn(move || lines(read, provider, false));
    std::thread::spawn(move || lines(std::io::stdin(), tx, true));
    let mut worker = Worker {
        row,
        ch,
        pipe,
        input,
        pending: None,
        submitted: None,
        starting: None,
        revising: false,
        last_grant: None,
        serial: 2,
        turn: String::new(),
        deadline: Some(Instant::now() + Duration::from_secs(60)),
    };
    let result = worker.run();
    worker.close(result.is_ok());
    result
}
impl Worker {
    fn change(&mut self, phase: &str, question: Option<String>) -> Result<()> {
        let f = &self.row.folder;
        let _lock = crate::project_sync::transaction(&f.config()?)?;
        let k = self.row.run();
        if let Some(old) = channel(f, &k)? {
            ensure!(old.identity == self.ch.identity, "This worker is obsolete");
            self.ch.pending = old.pending;
        }
        self.ch.phase = phase.into();
        self.ch.question = question;
        self.ch.time = now();
        self.ch.generation = token();
        self.ch.save(f, &k)
    }
    fn event(&self, kind: &str, title: &str, body: &str) -> Result<()> {
        let f = &self.row.folder;
        let _lock = crate::project_sync::transaction(&f.config()?)?;
        let ev = Event::new(
            self.row.plan,
            self.row.task,
            Some(&self.row.run()),
            kind,
            title,
            body,
        );
        println!("{}  {}", ev.title, ev.note);
        history::record(f, ev);
        Ok(())
    }
    fn turn(&mut self, text: &str, op: Option<String>) -> Result<()> {
        ensure!(
            self.starting.is_none() && self.pending.is_none(),
            "Another request is pending"
        );
        self.serial += 1;
        self.starting = Some((self.serial, op));
        self.deadline = Some(Instant::now() + Duration::from_secs(60));
        self.change("starting", None)?;
        send(
            &mut self.pipe,
            json!({"id":self.serial,"method":"turn/start","params":{
                "threadId":self.ch.thread,"input":[{"type":"text","text":text,"text_elements":[]}]
            }}),
        )
    }
    fn answer(&mut self, text: &str, op: Option<String>) -> Result<()> {
        let question = self.pending.as_ref().context("Question already closed")?;
        ensure!(
            !question.keys.is_empty(),
            "Answer permissions through the terminal only"
        );
        let values: Vec<_> = if question.keys.len() == 1 {
            vec![text]
        } else {
            text.split(" | ").collect()
        };
        if values.len() != question.keys.len() {
            println!("Enter one answer per question separated by ' | '.");
            return Ok(());
        }
        let mut answers = json!({});
        for (k, v) in question.keys.iter().zip(values) {
            answers[k] = json!({"answers":[v]});
        }
        let id = question.id.clone();
        if let Some(op) = op {
            self.submitted = Some((id.clone(), op));
        }
        send(
            &mut self.pipe,
            json!({"id":id,"result":{"answers":answers}}),
        )?;
        self.pending = None;
        self.change("working", None)
    }
    fn native(&mut self, line: &str) -> Result<()> {
        if line.is_empty() {
            return Ok(());
        }
        if let Some(q) = &self.pending {
            if !q.keys.is_empty() {
                return self.answer(line, None);
            }
            let decision = if line == format!("approve {}", q.code) {
                "accept"
            } else if line == format!("decline {}", q.code) {
                "decline"
            } else {
                println!(
                    "Use approve {} or decline {} for the displayed request.",
                    q.code, q.code
                );
                return Ok(());
            };
            send(
                &mut self.pipe,
                json!({"id":q.id,"result":{"decision":decision}}),
            )?;
            self.pending = None;
            self.change("working", None)?;
        } else if self.ch.phase == "idle" {
            self.turn(line, None)?;
        } else {
            println!("Codex is busy. Wait for this turn or queue a follow-up in Plans.");
        }
        Ok(())
    }
    fn request(&mut self, v: &Value, method: &str) -> Result<()> {
        let p = &v["params"];
        let id = v["id"].clone();
        let same = !self.ch.thread.is_empty()
            && p["threadId"] == self.ch.thread
            && p["turnId"] == self.turn;
        if same && self.pending.is_none() {
            if method == "item/tool/requestUserInput"
                && let Some(q) = p["questions"].as_array()
                && !q.is_empty()
                && q.len() <= 16
                && q.iter().all(|x| {
                    x["isSecret"] != true && x["id"].is_string() && x["question"].is_string()
                })
            {
                let text = q
                    .iter()
                    .map(|x| {
                        let mut t = x["question"].as_str().unwrap().to_string();
                        if let Some(items) = x["options"].as_array() {
                            for option in items {
                                if let Some(label) = option["label"].as_str() {
                                    t.push_str("\n• ");
                                    t.push_str(label)
                                }
                            }
                        }
                        t
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let body: String = text
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(3000)
                    .collect();
                self.pending = Some(Question {
                    id,
                    keys: q.iter().map(|x| x["id"].as_str().unwrap().into()).collect(),
                    code: String::new(),
                });
                let phase = if q.len() == 1 && body == text {
                    "question"
                } else {
                    "native_input"
                };
                self.change(phase, Some(body.clone()))?;
                self.event("question", "Question from Codex", &body)?;
                if phase == "native_input" {
                    println!("Enter one answer per question separated by ' | '.");
                }
                return Ok(());
            }
            if matches!(
                method,
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"
            ) {
                let code = token()[..6].to_string();
                println!(
                    "\nCodex permission request · {method}\n{}\nRespond here with approve {code} or decline {code}",
                    serde_json::to_string_pretty(&p)?
                );
                self.pending = Some(Question {
                    id,
                    keys: Vec::new(),
                    code,
                });
                self.change("approval", None)?;
                return self.event(
                    "approval",
                    "Native approval requested",
                    "Inspect the request in the STAR/FLUX terminal.",
                );
            }
        }
        // Fail closed on unknown, sensitive or concurrent provider requests.
        send(
            &mut self.pipe,
            json!({"id":id,"error":{"code":-32601,"message":"Request unavailable in this plan chat"}}),
        )
    }
    fn item(&self, item: &Value) -> Result<()> {
        match item["type"].as_str().unwrap_or("") {
            "agentMessage" => self.event("message", "Codex", item["text"].as_str().unwrap_or("")),
            "commandExecution" => self.event(
                "command",
                "Command finished",
                &match item["exitCode"].as_i64() {
                    Some(code) => format!(
                        "Exit {code} · {} ms",
                        item["durationMs"].as_u64().unwrap_or(0)
                    ),
                    None => "Exit status unavailable".into(),
                },
            ),
            "fileChange" => {
                let paths = item["changes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["path"].as_str())
                    .take(15)
                    .filter_map(|p| {
                        let p = Path::new(p);
                        let p = if p.is_absolute() {
                            p.strip_prefix(folders::root(&self.row.folder.config().ok()?)?)
                                .ok()?
                        } else {
                            p
                        };
                        let rel = p.to_str()?;
                        plan::relative(rel).then(|| rel.to_string())
                    })
                    .collect::<Vec<_>>();
                self.event(
                    "change",
                    "File change",
                    &format!(
                        "{} · {}",
                        item["status"].as_str().unwrap_or("reported"),
                        paths.join(", ")
                    ),
                )
            }
            "mcpToolCall" => self.event(
                "tool",
                "Tool call",
                &format!(
                    "{} · {}",
                    item["tool"].as_str().unwrap_or("tool"),
                    item["status"].as_str().unwrap_or("reported")
                ),
            ),
            _ => Ok(()),
        }
    }
    fn handle(&mut self, v: Value) -> Result<()> {
        if let Some(method) = v["method"].as_str() {
            if !v["id"].is_null() {
                return self.request(&v, method);
            }
            let p = &v["params"];
            if self.ch.thread.is_empty() || p["threadId"] != self.ch.thread {
                return Ok(());
            }
            match method {
                "turn/started" if self.starting.is_some() => {
                    self.turn = p["turn"]["id"].as_str().context("Invalid turn")?.into();
                }
                "item/completed" if p["turnId"] == self.turn => self.item(&p["item"])?,
                "serverRequest/resolved" => {
                    if self
                        .submitted
                        .as_ref()
                        .is_some_and(|(id, _)| p["requestId"] == *id)
                    {
                        let (_, op) = self.submitted.take().unwrap();
                        self.received(&op, "acknowledged", "Codex acknowledged this response")?;
                    }
                    if self
                        .pending
                        .as_ref()
                        .is_some_and(|q| q.id == p["requestId"])
                    {
                        self.pending = None;
                        self.change("working", None)?;
                    }
                }
                "turn/completed" if p["turn"]["id"] == self.turn => {
                    self.pending = None;
                    if let Some((_, op)) = self.submitted.take() {
                        self.received(&op, "unknown", "Turn ended before response acknowledgment")?;
                    }
                    let status = p["turn"]["status"].as_str().unwrap_or("unknown");
                    self.turn.clear();
                    self.change("idle", None)?;
                    self.event("turn", "Turn ended", status)?;
                    println!("Ready for a prompt. Type here or send a message from Plans.");
                }
                _ => {}
            }
        } else if let Some(id) = v["id"].as_u64() {
            let result = &v["result"];
            match id {
                1 => {
                    ensure!(result.is_object(), "Codex handshake failed");
                    send(&mut self.pipe, json!({"method":"initialized"}))?;
                    let root = folders::root(&self.row.folder.config()?).context("No folder")?;
                    send(
                        &mut self.pipe,
                        json!({"id":2,"method":"thread/start","params":{
                            "cwd":root,"ephemeral":false,"approvalPolicy":"on-request","approvalsReviewer":"user",
                            "sandbox":if self.row.task.is_some(){"workspace-write"}else{"read-only"}
                        }}),
                    )?;
                }
                2 => {
                    ensure!(self.ch.thread.is_empty(), "Duplicate provider conversation");
                    self.ch.thread = result["thread"]["id"]
                        .as_str()
                        .filter(|k| !k.is_empty() && k.len() < 256)
                        .context("Codex did not start a thread")?
                        .into();
                    let policy = result["sandbox"]["type"].as_str().unwrap_or("");
                    ensure!(
                        matches!(policy, "readOnly" | "workspaceWrite")
                            && (self.row.task.is_some() || policy == "readOnly")
                            && result["approvalPolicy"] == "on-request"
                            && result["approvalsReviewer"] == "user",
                        "Codex could not confirm the requested sandbox and approval policy"
                    );
                    self.event(
                        "start",
                        "Conversation connected",
                        "Codex · local app-server",
                    )?;
                    let prompt = std::mem::take(&mut self.row.prompt);
                    self.turn(&prompt, None)?;
                }
                _ if self.starting.as_ref().is_some_and(|(n, _)| id == *n) => {
                    let (_, op) = self.starting.take().unwrap();
                    self.deadline = None;
                    let revising = std::mem::take(&mut self.revising);
                    if let Some(turn) = result["turn"]["id"].as_str().filter(|s| !s.is_empty()) {
                        self.turn = turn.into();
                        self.change("working", None)?;
                        if revising {
                            self.mark_revision()?;
                        }
                        if let Some(op) = op {
                            self.received(&op, "acknowledged", "Codex accepted this turn")?;
                        }
                        self.event("turn", "Turn started", "Working")?;
                    } else {
                        self.change("idle", None)?;
                        if let Some(op) = op {
                            self.received(&op, "rejected", "Codex declined to start the turn")?;
                        }
                        self.event(
                            "error",
                            "Turn rejected",
                            "Check provider availability and account access.",
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn mark_revision(&self) -> Result<()> {
        let f = &self.row.folder;
        let c = f.config()?;
        let _lock = crate::project_sync::transaction(&c)?;
        let mut model = Model::load(f)?;
        if self.row.check(f, &model).is_err() {
            return Ok(());
        }
        let t = model
            .plan
            .task_mut(self.row.task.context("No revision task")?)?;
        if t.stage != plan::Stage::Done {
            t.stage = plan::Stage::Open;
            if let Some(a) = t.sessions.iter_mut().find(|s| s.epoch == self.row.epoch) {
                a.report = None;
            }
            model.plan.commit(&c)?;
            self.event(
                "revision",
                "Changes requested",
                "New evidence is required for review.",
            )?;
        }
        Ok(())
    }
    fn received(&self, id: &str, phase: &str, text: &str) -> Result<()> {
        let _lock = crate::project_sync::transaction(&self.row.folder.config()?)?;
        actions::delivery(id, phase, text)?;
        self.event("delivery", text, "")
    }
    fn claim(&mut self) -> Result<Option<Envelope>> {
        let f = &self.row.folder;
        let k = self.row.run();
        let Some(stale) = channel(f, &k)? else {
            return Ok(None);
        };
        let Some(op) = stale.pending else {
            return Ok(None);
        };
        let file = body_path(f, &k)?;
        let Ok(bytes) = fs::read(&file) else {
            return Ok(None);
        };
        let msg: Envelope = serde_json::from_slice(&bytes)?;
        if msg.operation != op {
            return Ok(None);
        }
        let queued = msg.phase == "working" && matches!(msg.delivery, Delivery::Message { .. });
        let expired = msg.expires <= now();
        // A queued next-turn message must expire or be revoked even when the
        // current turn takes a long time. Always check again at delivery.
        let waiting = queued && !expired && !matches!(self.ch.phase.as_str(), "idle" | "ended");
        if waiting
            && self
                .last_grant
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return Ok(None);
        }
        let grant = control(Control::Valid {
            actor: msg.actor.clone(),
        })
        .is_ok_and(|v| v["valid"] == true);
        self.last_grant = Some(Instant::now());
        if waiting && grant {
            return Ok(None);
        }
        let c = f.config()?;
        let _lock = crate::project_sync::transaction(&c)?;
        let Some(mut ch) = channel(f, &k)? else {
            return Ok(None);
        };
        if ch.pending.as_ref() != Some(&op) {
            return Ok(None);
        }
        let model = Model::load(f)?;
        let current = grant
            && f.writable().is_ok()
            && self.row.check(f, &model).is_ok()
            && ch.live()
            && ch.identity == msg.identity
            && ch.identity == self.ch.identity
            && ch.thread == msg.thread
            && (ch.generation == msg.generation || queued && ch.phase == "idle");
        let stopped = matches!(msg.delivery, Delivery::Stop);
        let done = self.row.task.is_some_and(|id| {
            !model
                .plan
                .task(id)
                .is_ok_and(|t| t.stage != plan::Stage::Done)
        });
        let (status, summary) = if expired {
            ("expired", "Queued request expired")
        } else if !current || (done && !stopped) {
            ("rejected", "Assignment, turn or authority changed")
        } else {
            ("claimed", "Claimed by the assigned provider worker")
        };
        actions::delivery(&op, status, summary)?;
        ch.pending = None;
        if status == "claimed" {
            // Prevent a second write in the interval before pipe delivery.
            ch.phase = "starting".into();
            ch.generation = token();
            ch.time = now();
        }
        ch.save(f, &k)?;
        self.ch.pending = None;
        fs::remove_file(file)?;
        if status != "claimed" {
            self.event("delivery", summary, "")?;
            return Ok(None);
        }
        self.revising = matches!(msg.delivery, Delivery::Message { revise: true, .. });
        Ok(Some(msg))
    }
    fn run(&mut self) -> Result<()> {
        self.change("starting", None)?;
        send(
            &mut self.pipe,
            json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"starflux_plans","version":env!("CARGO_PKG_VERSION")}}}),
        )?;
        let mut polled = Instant::now();
        loop {
            ensure!(
                self.deadline.is_none_or(|t| Instant::now() < t),
                "Provider response timed out"
            );
            match self.input.recv_timeout(Duration::from_millis(200)) {
                Ok(Input::Provider(v)) => self.handle(v)?,
                Ok(Input::Native(line)) => self.native(&line)?,
                Ok(Input::Closed) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                    bail!("Provider disconnected")
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            }
            if polled.elapsed() >= Duration::from_millis(180) {
                polled = Instant::now();
                if let Some(msg) = self.claim()? {
                    match msg.delivery {
                        Delivery::Stop => {
                            self.received(
                                &msg.operation,
                                "acknowledged",
                                "Provider worker accepted the stop request",
                            )?;
                            return Ok(());
                        }
                        Delivery::Message { text, .. } if msg.phase == "question" => {
                            self.answer(&text, Some(msg.operation))?
                        }
                        Delivery::Message { text, .. } => self.turn(&text, Some(msg.operation))?,
                        Delivery::Withdraw { .. } => bail!("Unexpected delivery"),
                    }
                }
            }
        }
    }
    fn close(&mut self, stopped: bool) {
        if let Some((_, Some(op))) = self.starting.take() {
            let _ = self.received(&op, "unknown", "Disconnected before acknowledgment");
        }
        if let Some((_, op)) = self.submitted.take() {
            let _ = self.received(&op, "unknown", "Disconnected before reply acknowledgment");
        }
        let _ = self.change("ended", None);
        let _ = self.claim();
        let _ = self.event(
            "end",
            if stopped {
                "Chat stopped"
            } else {
                "Provider disconnected"
            },
            "No request will be replayed.",
        );
    }
}
